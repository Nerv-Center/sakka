# Changelog
All notable changes to this project will be documented in this file. See [conventional commits](https://www.conventionalcommits.org/) for commit guidelines.

- - -
## 1.0.0-rc.16 - 2026-10-18
#### Bug Fixes
- (**web**) allow preparation of the pinned Stylelint package - (c7a9289) - 0xdev

- - -

## 1.0.0-rc.15 - 2026-10-17
#### Bug Fixes
- (**ci**) quote the Tinymist CI compatibility command - (76893e6) - 0xdev
#### Documentation
- say the theme manifest maps slots to containers - (6bc2071) - 0xdev
- drop plan stage and item labels from comments - (1bb367e) - 0xdev
- state the facts in comments that only pointed elsewhere - (d188bcb) - 0xdev
- state the facts in comments that named tasks or design docs - (09309f6) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.15 - (c6fd271) - 0xdev

- - -

## 1.0.0-rc.14 - 2026-10-17
#### Features
- (**engine**) add bench recipe for criterion benchmarks - (d48c0ff) - 0xdev
- (**engine**) budget reputation-provider calls against the published allowance - (dc5cc56) - 0xdev
- (**engine**) carry Tor/VPN blocklists across an IP-reputation checker rebuild - (629c150) - 0xdev
- (**engine**) reputation settings hot-apply to the running checker - (4b2ee46) - 0xdev
- (**engine**) IP-reputation checker is swappable at runtime - (80cae57) - 0xdev
- (**engine**) block log gains a 24h hourly ring and a last-block record - (5f26cb0) - 0xdev
- (**engine**) one home posts partial serves all three type names - (d5cf2ac) - 0xdev
- (**engine**) unified posts rendering with per-source default headings - (ce7a876) - 0xdev
- (**engine**) one posts section type with a source, legacy names aliased - (60e4b3d) - 0xdev
- (**engine**) sakka theme migrate rewrites legacy Tera syntax in user themes - (388ff60) - 0xdev
- (**engine**) instance admins set a space's delegation ceiling over HTTP - (4589ec4) - 0xdev
- (**engine**) admin bar style setting is the reader bar's instance default - (69093c1) - 0xdev
- (**engine**) write-only instance secrets endpoints - (32eab1b) - 0xdev
- (**engine**) space-scoped settings endpoint - (5c7a128) - 0xdev
- (**engine**) instance + user scoped settings endpoints - (9b37ad6) - 0xdev
- (**engine**) scoped settings apply engine with restart metadata - (1aad275) - 0xdev
- (**engine**) scoped settings read engine - (e942f1f) - 0xdev
- (**engine**) manifest validation engine - (25cc325) - 0xdev
- (**engine**) manifest user + space inventories - (505a967) - 0xdev
- (**engine**) settings manifest types + instance inventory - (f4c0f56) - 0xdev
- (**web**) unify settings rows and inline persistence - (007d5e5) - 0xdev
- (**web**) SettingRow, one manifest-driven row with inline commit state - (455cf69) - 0xdev
- (**web**) settings.fields i18n keys with coverage test - (97eb905) - 0xdev
- (**web**) useSettingCommit with revert, undo and confirm - (a86f265) - 0xdev
- (**web**) settings manifest, scope and rebuild helpers - (1a72d34) - 0xdev
- (**web**) the firewall hero reports a layer that is on but enforcing nothing - (8bfe007) - 0xdev
- (**web**) firewall automated tab — instant-apply levels, categories, country rules - (333fca6) - 0xdev
- (**web**) firewall rules tab — unified lazy list with per-row verdict - (9d87a45) - 0xdev
- (**web**) firewall dashboard tab - cockpit telemetry + three-state layers - (0c1138f) - 0xdev
- (**web**) localize the unified Logs page - (0979722) - 0xdev
- (**web**) LogsPage merges audit/firewall/honeypot/encode into one filterable feed - (cba7b97) - 0xdev
- (**web**) LogFeed component with inline-expandable typed detail rows - (2ae4b32) - 0xdev
- (**web**) LogEntry model and source adapters for audit/firewall/honeypot/encode - (e0a54d9) - 0xdev
- (**web**) add MultiSelect, a reusable multi-value filter dropdown - (6ceca9e) - 0xdev
- (**web**) require a response contract on every request() call - (1bd72be) - 0xdev
- (**web**) useAuth accepts a drifted auth/me in production builds - (91f5706) - 0xdev
- (**web**) dev-throw/prod-log response-contract policy with noContent and unvalidated sentinels - (65930f6) - 0xdev
- (**web**) posts section edits as a stream or a shelf - (ec8c1e8) - 0xdev
- (**web**) '/' focuses the settings search box - (7e3f4be) - 0xdev
- (**web**) accessible ToggleSwitch and FormField association - (f4c955e) - 0xdev
- (**web**) editor settings as a full page on the settings shell - (29f4560) - 0xdev
- (**web**) branding settings own the site identity scalars - (e999dd7) - 0xdev
- (**web**) admin settings hub on the settings shell - (87a219f) - 0xdev
- (**web**) settings search index with manifest parity gates - (e5aa7e1) - 0xdev
- (**web**) SettingsShell and settings search components - (a679cd5) - 0xdev
- (**web**) one save footer for kanri space settings via a multi-registrant save context - (26b0c12) - 0xdev
- (**web**) write-only SecretInput driven by secrets_set, adopted for integrations - (bdecb5d) - 0xdev
- (**web**) RadioCardGroup — accessible card-style radio selection - (8d00c07) - 0xdev
- (**web**) surface restart-required settings with a warning badge and post-save notice - (82b3022) - 0xdev
- (**web**) scoped settings client with legacy adapters - (7525b4a) - 0xdev
- integrate editable sites and confined compilation - (5411555) - 0xdev
- add themed section pages with scoped customization - (d4ca8f6) - 0xdev
- add encoding recipes and stream protected outputs - (92407aa) - 0xdev
- integrate space policies and appearance editors - (a7a8206) - 0xdev
- enforce and observe crawler policies - (f7f57dd) - 0xdev
- render theme gallery from validated palette metadata - (6eb8bce) - 0xdev
- the firewall dashboard shows which provider is holding back, and why - (2b9048b) - 0xdev
- firewall status distinguishes an empty blocklist from off - (344f687) - 0xdev
- firewall status carries 24h telemetry; allow/blocklists paginate - (363de93) - 0xdev
- validate page, remix, library, bundle, and build API responses - (aa704db) - 0xdev
- validate auth, passkey, TOTP, and OIDC API responses - (3a71124) - 0xdev
- validate git, version, and remote API responses - (7005384) - 0xdev
- validate user, permission, membership, and invitation API responses - (9624ebb) - 0xdev
- validate firewall, honeypot, audit, and crawler API responses - (e041fc1) - 0xdev
- validate scoped-settings API responses - (2973ddd) - 0xdev
- validate theme catalog, component, layout, and addon API responses - (802467e) - 0xdev
- validate theme file, token, structure, and appearance API responses - (47e490e) - 0xdev
- validate media and stats API responses - (ee34b2b) - 0xdev
- validate post, category, trash, and tag API responses - (686939f) - 0xdev
- validate spaces and portal API responses against generated contracts - (11a42e7) - 0xdev
- totp status reports when two-factor was configured - (8d05794) - 0xdev
- users set their display name from the profile page - (bca750f) - 0xdev
- emit settings manifest through the api codegen chain - (b61ab90) - 0xdev
#### Bug Fixes
- (**ci**) run both schema emitters so the settings manifest drift gate is real - (7003943) - 0xdev
- (**engine**) tell a rate-limited provider apart from a broken one - (3a4a0da) - 0xdev
- (**engine**) stop capping a blocklist download at the provider timeout - (97f7fde) - 0xdev
- (**engine**) stop a reputation-provider outage from parking a thread per IP - (425ef66) - 0xdev
- (**engine**) correct the VPN-list guard's rationale, log via tracing - (8247128) - 0xdev
- (**engine**) fix the dead X4BNet VPN list URL, guard against empty fetches - (ce5ee13) - 0xdev
- (**engine**) stop the coalescing rebuild from dropping a queued caller's write - (08c5e3b) - 0xdev
- (**engine**) cap a post's version-history page - (f4bcfba) - 0xdev
- (**engine**) coalesce IP-reputation rebuilds to close a cancellation gap - (f872deb) - 0xdev
- (**engine**) bound and offload blocking IP-reputation HTTP calls - (bdfb100) - 0xdev
- (**engine**) serialize IP-reputation checker rebuilds - (56ff870) - 0xdev
- (**engine**) saturate requeued block-occurrence counts, document record_block_at ordering assumption - (57cd4ac) - 0xdev
- (**engine**) stop leaking firewall posture from public settings read - (bcc7771) - 0xdev
- (**engine**) re-queue failed block-flush writes, don't drop them - (1d4e109) - 0xdev
- (**engine**) flush block events as occurrence deltas, not re-sent snapshots - (ba45f53) - 0xdev
- (**engine**) reputation hot-apply covers secrets, import, DB errors - (b675a29) - 0xdev
- (**engine**) posts section validates its source at the write boundary - (5d1ede9) - 0xdev
- (**engine**) home sections preview no longer needs every theme site-wide - (ba6b118) - 0xdev
- (**engine**) build results report which themes were excluded, and why - (929c139) - 0xdev
- (**engine**) theme migrate rewrites only inside Tera expressions - (e7a6dc5) - 0xdev
- (**engine**) scaffold prune logs what it removes - (39ff94c) - 0xdev
- (**engine**) scaffold restore prunes files the scaffold no longer ships - (aa175f8) - 0xdev
- (**engine**) dangling theme assignments fall back to the default theme - (f90201c) - 0xdev
- (**engine**) a broken theme no longer kills the whole site build - (79b85d1) - 0xdev
- (**engine**) logo falls back to medium width when size is unset - (648dd56) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) mac_config becomes admin-readable policy instead of a write-only secret - (e5fcd51) - 0xdev
- (**engine**) clear space cover_remix_id on zero, matching the wire contract - (8b84aee) - 0xdev
- (**engine**) accept the legacy 1/0 boolean vocabulary for user preferences - (e15c690) - 0xdev
- (**engine**) accept empty default_visibility as unset in the settings manifest - (95d21c5) - 0xdev
- (**engine**) tighten settings import validation parity - (f93bf16) - 0xdev
- (**engine**) settings export v2 carries non-manifest config in a tolerant extra map - (b89158a) - 0xdev
- (**engine**) settings export v2 excludes secrets and covers TOML infra keys - (08800ae) - 0xdev
- (**engine**) trigger commit and rebuild after space settings patch - (3156c82) - 0xdev
- (**engine**) require space visibility at validation, closing a theme partial-write window - (f6f3110) - 0xdev
- (**engine**) correct manifest pref types to match wire reality - (cffd0cf) - 0xdev
- (**web**) preserve preview width edits during resize - (2aeaa64) - 0xdev
- (**web**) precompile locales without glob dependencies - (8a42a58) - 0xdev
- (**web**) unify scoped settings and save feedback - (574f0b4) - 0xdev
- (**web**) improve shared control sizing and accessibility - (1b2b4a0) - 0xdev
- (**web**) settings coverage test asserts strings, migration warns - (f227500) - 0xdev
- (**web**) useSettingCommit guards every entry point, hooks run after save - (4ea00cb) - 0xdev
- (**web**) a blocklist that failed to load reads "Not blocking", not "Not configured" - (2d0e079) - 0xdev
- (**web**) label the add-rule modal's ip and note inputs - (8d60dd8) - 0xdev
- (**web**) firewall rules cache race + missing ARIA labels - (4fe73f7) - 0xdev
- (**web**) custom threshold stepper disables while committing; relink search index to Automated tab - (cd9496b) - 0xdev
- (**web**) reconcile firewall rule flips with server truth - (60cc400) - 0xdev
- (**web**) firewall kill switch is optimistic; dashboard tests unmount - (29af450) - 0xdev
- (**web**) read timezone-less log timestamps as UTC and format honeypot first-seen - (3c7708b) - 0xdev
- (**web**) posts pickers request the full 500-post ceiling - (482fc16) - 0xdev
- (**web**) slash hotkey works on layouts where / needs Shift - (a8f5cc3) - 0xdev
- (**web**) settings review carries — race, ARIA, dead handler, escaping - (08ab620) - 0xdev
- (**web**) quick settings popover no longer closes on its own opening click - (2aa20ac) - 0xdev
- (**web**) branding save rebuilds the public site - (f1197da) - 0xdev
- (**web**) editor settings jump opens the Advanced disclosure to land - (7da851b) - 0xdev
- (**web**) unset logo position and size read as Default, not None - (a4156dc) - 0xdev
- (**web**) drop bot protection's internal title now that the hub header carries it - (3c824e8) - 0xdev
- (**web**) search index gates both directions and routes cross-page jumps - (01a3262) - 0xdev
- (**web**) settings search matches section labels and stops advertising unwired shortcuts - (56fc87a) - 0xdev
- (**web**) kanri presentation discard reverts to server state, not the stale mount prop - (85be8fb) - 0xdev
- (**web**) kanri presentation edits revert on discard like the rest of the footer - (521ac76) - 0xdev
- (**web**) drop the duplicated custom-flag count line - (7193a68) - 0xdev
- (**web**) restore tier-card fidelity — custom detail, default annotation, orange badge - (1b2a249) - 0xdev
- (**web**) render RadioCardGroup detail outside the radio button, matching the source design - (d156727) - 0xdev
- (**web**) neutral page-mode badge and secrets-only restart-reset assertion - (a4f4385) - 0xdev
- (**web**) render SectionCard subtitle, description, and actions that callers already pass - (603a9cc) - 0xdev
- (**web**) read integrations settings from their real runtime-settings keys - (3270219) - 0xdev
- (**web**) send the GeoIP database path when saving integrations - (0ed92fa) - 0xdev
- recover failed previews without weakening isolation - (a966830) - 0xdev
- preserve preview controls behind opaque iframe isolation - (c1e4c35) - 0xdev
- reclaim idle limiter buckets without blocking async workers - (fa5d4a7) - 0xdev
- bind OIDC flows to their originating browser - (0b083c5) - 0xdev
- update Ammonia for case-insensitive CSS URLs - (aeca227) - 0xdev
- keep staged binaries out of runtime image layers - (c3eeafc) - 0xdev
- accept CRLF frontmatter in content files - (4b5f663) - 0xdev
- make container builds and compiler startup portable - (6cd12e9) - 0xdev
- replace vulnerable Stylelint glob dependencies - (f8d56f7) - 0xdev
- update runtime dependencies and complete delta audits - (833512d) - 0xdev
- publish complete immutable site generations - (ec5341b) - 0xdev
- update h2 and record reviewed Rust dependency deltas - (efa748a) - 0xdev
- exclude private posts from public content graphs - (82afccc) - 0xdev
- store portal server previews outside public output - (5c4fc1b) - 0xdev
- align post timestamps and responsive table actions - (897222d) - 0xdev
- finish editor recovery and private duplication - (b2ea2ab) - 0xdev
- clarify access policies and audit identities - (1a6fa2f) - 0xdev
- negative pagination limits no longer disable the cap - (5064bba) - 0xdev
- clamp negative pagination limits instead of only capping above - (e5009bf) - 0xdev
- validate the profile PATCH response against its generated schema - (981bfc8) - 0xdev
- share the hub attempt-failure type and cover the preview render path - (a8dd955) - 0xdev
- keep the lsp resolution doc on its function and pin the auth-theme wire key - (0403924) - 0xdev
- block-event reason is a closed enum in the contract - (2ca20c9) - 0xdev
- close the component-source and finding-severity contracts, keep heroPreview string-safe - (3044d20) - 0xdev
- display names reject bidi override characters and surface server errors - (c064fc6) - 0xdev
#### Performance Improvements
- (**engine**) only offload a reputation check that can actually block - (886ae90) - 0xdev
#### Documentation
- (**engine**) correct the history-limit comment to match the clamp - (6ca0465) - 0xdev
- (**engine**) own the reputation check's fail-open decision in the comment - (9b3aa02) - 0xdev
- (**engine**) sharpen the pagination clamp's rationale and mark it must-use - (4f8010f) - 0xdev
- (**engine**) migrate test comment states the corruption cases directly - (fd3c78c) - 0xdev
#### Tests
- (**engine**) assert the Tor/VPN carry tests install a new checker - (a1e22ae) - 0xdev
- (**engine**) prove update_portal_config leaves header/footer alone when omitted - (d865c2b) - 0xdev
- (**engine**) drive the settings round-trip gate through the real handlers - (9846f6c) - 0xdev
- (**engine**) settings manifest parity gates - (ca5f2b3) - 0xdev
- (**engine**) cover Float/Int in settings validation - (2fb2a21) - 0xdev
- (**web**) await role persistence and scope added sections - (5075762) - 0xdev
- (**web**) isolate shared browser fixture state - (a87ad61) - 0xdev
- (**web**) keep the firewall page's status fixture in step with the dashboard's - (f8ee1a0) - 0xdev
- (**web**) cover removing a firewall rule through the UI - (357027f) - 0xdev
- (**web**) firewall e2e — three tabs, instant apply, verdict flip, three-state hero - (8d61935) - 0xdev
- (**web**) e2e drives the unified Logs page - (c9cd71f) - 0xdev
- (**web**) cover the logs action-failure path and drop the dead subtitle prop - (04933a8) - 0xdev
- (**web**) allowlist reason names the error-body raw-fetch sites too - (d9cb5c6) - 0xdev
- (**web**) quick-edit posts mock carries the full PostEntry contract - (8a94466) - 0xdev
- (**web**) scope the contract-guard claim and harden the canary shape - (7732fd7) - 0xdev
- (**web**) e2e page fixture fails specs on contract-validation console errors - (b86f326) - 0xdev
- (**web**) pin the direct-fetch allowlist - (721cc34) - 0xdev
- (**web**) pin the posts-body scope guard and mode-switch preservation - (17d3978) - 0xdev
- (**web**) e2e covers the posts section stream-and-shelf flow - (4644f08) - 0xdev
- (**web**) e2e raises role ceilings through the new admin endpoint - (49148eb) - 0xdev
- (**web**) settings specs assert headings, not ambiguous text matches - (c1510a9) - 0xdev
- (**web**) card specs write space settings through the scoped PATCH - (babf667) - 0xdev
- (**web**) hero section row label is 'Hero', not 'Hero Banner' - (5c9740a) - 0xdev
- (**web**) e2e specs catch up with switch roles, shell rail, and sections editor - (d0905c3) - 0xdev
- (**web**) e2e bootstrap raises the role ceiling before its space-admin grant - (d334e2d) - 0xdev
- verify publication and restore browser fixture state - (c69f6d6) - 0xdev
- invitation counts asserted page-independent under negative limits - (b8d4773) - 0xdev
#### Refactoring
- (**engine**) extract shared page-window clamp helper - (84aa1b8) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) replace monolithic settings PUT and preferences handler with scoped settings API - (8bea725) - 0xdev
- (**web**) derive the firewall types from the generated contract - (eee85fc) - 0xdev
- (**web**) drag the honeypot list out to Logs - (50788b1) - 0xdev
- (**web**) sweep the now-dead firewall status fetch after the log removal - (05acfac) - 0xdev
- (**web**) drag the firewall connection log out to Logs - (f939497) - 0xdev
- (**web**) route /admin/logs and fold the audit page into it - (76d972f) - 0xdev
- (**web**) one guard for the home posts-body handoff - (31fa1db) - 0xdev
- (**web**) settings polish — error banner, card descriptions, honest tests - (78a4a6a) - 0xdev
- (**web**) profile on the shared components with full localization - (5b3c490) - 0xdev
- (**web**) quick settings popover replaces the editor settings dialog - (e7dce4b) - 0xdev
- (**web**) bot protection joins the settings hub with redirects - (c392f25) - 0xdev
- (**web**) MFA mode rows on SegmentedControl - (80c2a39) - 0xdev
- (**web**) NumberStepper for the settings number inputs - (71498b0) - 0xdev
- (**web**) shared ToggleSwitch across content, git, and media settings - (5858f5a) - 0xdev
- (**web**) bot protection tiers on RadioCardGroup, flags on ToggleSwitch - (426d0f9) - 0xdev
- (**web**) align ConfirmModal to its callers' API and replace native confirms in settings surfaces - (f4fdf4c) - 0xdev
- extract section preview API helpers - (22d9e7c) - 0xdev
- extract preview fixtures and API unit tests - (5dbcab1) - 0xdev
- separate server administration from CLI commands - (0f0ffbd) - 0xdev
- move invitation tests into a child module - (eaf0737) - 0xdev
- split settings tests by topic - (240a5f5) - 0xdev
- extract settings manifest unit tests - (5d3ae88) - 0xdev
- extract scoped settings test modules - (e36037d) - 0xdev
- extract API routes and build client - (e76f24b) - 0xdev
- extract space API tests into a child module - (2a100f9) - 0xdev
- separate page rendering and schema tests by topic - (d8d1895) - 0xdev
- separate template regression tests - (4691a3c) - 0xdev
- extract API regression tests - (504089a) - 0xdev
- extract public post card projections - (e036ec9) - 0xdev
- group post regressions by behavior - (66d7775) - 0xdev
- separate post mutations and metadata - (815bd63) - 0xdev
- extract blog and wiki article rendering - (d5ec89b) - 0xdev
- extract shared interaction styles - (e1c6bee) - 0xdev
- separate page routes and renderer tests - (1a5e1bc) - 0xdev
- remove the unused standalone async build entrypoint - (49cc69d) - 0xdev
- extract content graph tests - (fb87fc6) - 0xdev
- extract component fixtures and regression tests - (bc68e6f) - 0xdev
- extract portal tests and shared API request helper - (12f8376) - 0xdev
- separate build and server responsibilities - (ca7719a) - 0xdev
- extract encoding admin and local storage tests - (2f6bdb2) - 0xdev
- extract post API tests into a child module - (230b5c5) - 0xdev
- separate editor controller and LSP tests - (22dd799) - 0xdev
- extract theme catalog and CSS test modules - (01842e8) - 0xdev
- extract the IP-reputation checker builder from server startup - (d829e2f) - 0xdev
- bound the honeypot admin list explicitly - (387ec4c) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.14 - (88159b6) - 0xdev
- (**web**) explain Option widening in code terms in comments and test names - (929df5b) - 0xdev
- format the Rust workspace - (6e1ad39) - 0xdev
- update vulnerable dependencies and release checks - (2378efa) - 0xdev
- update the vendored exclude script - (fefe143) - 0xdev
- update vendored exclude script - (6bde1ad) - 0xdev
- merge settings row and commit model - (9305f6e) - 0xdev
- refresh vendored just exclude - (efe253d) - 0xdev
- vendor just exclude for analyzer worktree exclusions - (1370eeb) - 0xdev
- ignore worktree copies in search and language servers - (5950840) - 0xdev
- gitignore .docs-vault.json - (7831ad1) - 0xdev

- - -

## 1.0.0-rc.13 - 2026-07-14
#### Features
- (**engine**) confine blender render (sandbox slice 2) - (6471450) - 0xdev
- (**engine**) confine render subprocesses (sandbox slice 1, clean tools) - (4cbee73) - 0xdev
- (**engine**) backdrop layer - top artwork that bleeds into the page - (cf30524) - 0xdev
- (**engine**) section field schema carries grouping + control hints - (4d30903) - 0xdev
- (**engine**) plumb home section layout to a data-layout attribute - (4f52449) - 0xdev
- (**engine**) POST /home-sections/render — 1:1 home preview token - (e45fb69) - 0xdev
- (**engine**) render_home_preview — full home from unsaved sections+chrome, forced mode - (fddf2fb) - 0xdev
- (**theme**) post-card layout arrangements for home sections - (fbf12cf) - 0xdev
- (**theme**) space-card layout arrangements + list/masonry normalization - (7da3241) - 0xdev
- (**web**) adopt eslint (essential tier) and fix its findings - (3980b69) - 0xdev
- (**web**) Backdrop section in the theme editor's Background panel - (b6e99ee) - 0xdev
- (**web**) sections editor renders schema field groups - (b790bc8) - 0xdev
- (**web**) card-style picker becomes a trigger + full-screen modal - (b92796e) - 0xdev
- (**web**) EditorDialog gains a full-screen size - (7f0daf6) - 0xdev
- (**web**) number fields use an admin-styled stepper, not the native spinner - (be3a84b) - 0xdev
- (**web**) theme-token lint catches white keyword + raw accent hexes - (e22141f) - 0xdev
- (**web**) card-style picker shows whole card scaled to fit - (739ec81) - 0xdev
- (**web**) home portal preview renders 1:1 via /home-sections/render - (14a2dc0) - 0xdev
- (**web**) renderHomePreview client + usePreviewFrame.renderToken - (227d32b) - 0xdev
- (**web**) FixturePreview in-preview toggle + theme-editor mode control - (f3d0912) - 0xdev
- (**web**) picker preview galleries follow admin dark mode - (ffc96b9) - 0xdev
- (**web**) catch raw grays in scoped <style>, sweep chrome to tokens - (7155193) - 0xdev
- (**web**) dark-mode portal editor chrome + reactive live preview - (1febbda) - 0xdev
#### Bug Fixes
- (**engine**) sign private media URLs on the S3 backend - (b1b5575) - 0xdev
- (**engine**) extend the IP firewall and rate limit to the public surface - (c2c18c9) - 0xdev
- (**engine**) resolve the real client IP across all firewall consumers - (f66c462) - 0xdev
- (**engine**) derive stored media Content-Type from the validated extension - (2b306fc) - 0xdev
- (**engine**) floor admin-WAN MFA to Required even when policy says Exempt - (9fc8f63) - 0xdev
- (**engine**) enforce the admin-WAN MFA floor on OIDC login - (287ad48) - 0xdev
- (**engine**) revoke DB sessions on password change and admin reset - (51430a2) - 0xdev
- (**engine**) roll back a media upload when its row insert fails - (e4bfcf0) - 0xdev
- (**engine**) gate private .webp/.avif originals in the media serve path - (b12af9d) - 0xdev
- (**engine**) validate category color at the write boundary - (c510f96) - 0xdev
- (**engine**) default-deny the tinymist LSP proxy to an editor allow-list - (ea40096) - 0xdev
- (**engine**) close user-CSS addon sandbox bypasses - (9b8461b) - 0xdev
- (**engine**) close RBAC gaps from the Phase 2 audit - (8797716) - 0xdev
- (**engine**) harden admin bootstrap, invitation redemption, and setup - (3d38299) - 0xdev
- (**engine**) cap the regenerable variant cache to bound disk growth - (d368cac) - 0xdev
- (**engine**) harden baitai job-submit against backend spoofing and queue flooding - (d2c8fa5) - 0xdev
- (**engine**) minify CSS through a real parser, not a text stripper - (bb14546) - 0xdev
- (**engine**) keep the archcard rule out of its own comment - (29113d7) - 0xdev
- (**engine**) stop masonry flattening space cards to display:block - (273ee8c) - 0xdev
- (**engine**) honor absolute media URLs and alias legacy card style - (e1d8daa) - 0xdev
- (**engine**) guard home preview endpoints and cache content graph - (6589f59) - 0xdev
- (**engine**) validate space section colors against CSS injection - (e68fc83) - 0xdev
- (**engine**) enforce auth-policy coverage for merged sub-routers - (cf88a12) - 0xdev
- (**engine**) broadsheet layout renders an actual newspaper front page - (55f9709) - 0xdev
- (**engine**) catalog preview tiles are briefly browser-cacheable - (a2a59e3) - 0xdev
- (**engine**) validate section bg_color as hex or named color - (26e30d5) - 0xdev
- (**engine**) cache templates and cap sections on the home render endpoint - (bec7fee) - 0xdev
- (**engine**) home grid renders any catalog card style, not a legacy list - (183ab27) - 0xdev
- (**preview**) extract store_preview_html helper; apply eviction to render_home_endpoint - (2885819) - 0xdev
- (**theme**) normalize all card styles in list/masonry/broadsheet layouts - (1d7cc0d) - 0xdev
- (**web**) give hand-rolled admin inputs the input-base tokens - (ecf385d) - 0xdev
- (**web**) scan .ts nav registries so their icon classes ship - (c7fbc03) - 0xdev
- (**web**) drop dead renderers, add number entry, fix i18n placeholder - (d8a6282) - 0xdev
- (**web**) sequence-guard the preview iframe and revoke blobs - (cb45a3a) - 0xdev
- (**web**) theme editor's palette seed uses ColorSeedInput - (1ee88a2) - 0xdev
- (**web**) seeded schema defaults don't count as set for group disclosure - (f099dad) - 0xdev
- (**web**) picker stage frames preload once; picking swaps instantly - (f2c7f70) - 0xdev
- (**web**) login honors dark mode and never paints pitch black - (4758eea) - 0xdev
- (**web**) gradient-stop hover ring uses the admin accent token - (5dec297) - 0xdev
- correct backdrop and background-effect editing - (bef361f) - 0xdev
- hero mascot actually renders, anchors, and flips - (7bfebf0) - 0xdev
#### Performance Improvements
- (**web**) precompile locale messages with unplugin-vue-i18n - (ac4505c) - 0xdev
#### Documentation
- (**engine**) confinement is Linux-only by design, not a pending Windows TODO - (3388602) - 0xdev
- (**engine**) mark CARD_STYLES as not a render gate - (e4c4c21) - 0xdev
#### Tests
- (**engine**) pin the RBAC model - top-level router gate + capability matrix - (194acf5) - 0xdev
- (**engine**) scope the minify idempotence property to clean input - (45b4583) - 0xdev
#### Refactoring
- (**engine**) rename the "custom" card style to "goo" - (24f383d) - 0xdev
- (**engine**) extract render_home_inner shared by render_home and the preview - (a1d571d) - 0xdev
- (**web**) tokenize raw accent hexes + enforce the accent lint rule - (a9bb5d7) - 0xdev
- (**web**) localize the media-encoder queue page - (68c7c74) - 0xdev
#### Miscellaneous Chores
- (**deps**) modernize to latest major versions and consolidate - (d95aa5c) - 0xdev
- (**engine**) clear unused-code warnings - (0476159) - 0xdev
- (**security**) document unfixable transitive advisories - (17e6170) - 0xdev
- (**version**) 1.0.0-rc.13 - (f9caaae) - 0xdev
- adopt shared just library - (9c7a11c) - 0xdev
#### Style
- repair the theme-css stylelint gate - (afc80e4) - 0xdev

- - -

## 1.0.0-rc.12 - 2026-06-21
#### Features
- (**api**) /api/v1/convert worker contract with scoped-token auth - (88de90c) - 0xdev
- (**api**) convert-scoped tokens cannot authenticate user routes - (66bc576) - 0xdev
- (**baitai**) relay the hub admin SSE into Sakka's event channel - (2f67947) - 0xdev
- (**baitai**) proxy the admin queue to the hub (list/retry/cancel) - (719a766) - 0xdev
- (**baitai**) hub admin queue carries params, error_log, encoder_online - (c253b81) - 0xdev
- (**baitai**) align hub worker routes so one worker serves both modes - (101b6a4) - 0xdev
- (**baitai**) submit cutover to the hub (opt-in, absolute caps) - (02ee2e4) - 0xdev
- (**baitai**) Sakka->hub submit client (verified against the live hub) - (c91de3a) - 0xdev
- (**baitai**) route every enqueue site through the submit cap authority - (07f17a3) - 0xdev
- (**baitai**) cap authority on the submit side; next_job relays refs - (866acc0) - 0xdev
- (**baitai**) persist submit-time capability refs on baitai_jobs - (ef5785d) - 0xdev
- (**baitai**) byte plane via capability URLs (claim-time minted, worker uses outputs) - (01f9991) - 0xdev
- (**baitai**) unauthenticated capability media endpoints (GET/PUT /media-cap) - (afa9535) - 0xdev
- (**baitai**) media_cap HMAC capability token (read/write, path-scoped, expiring) - (78def43) - 0xdev
- (**baitai**) CLI to mint baitai submit/worker API keys - (8b05d59) - 0xdev
- (**baitai**) authenticated control-plane submit + status API - (4b5e446) - 0xdev
- (**baitai**) control-plane submit/status DTOs in baitai-types - (3c1ca5c) - 0xdev
- (**baitai**) baitai's own API-key store (submit/worker roles) - (e08cf2f) - 0xdev
- (**baitai**) serve AV1/normalized variants for space-card cover videos - (49d3d1f) - 0xdev
- (**baitai**) push live admin-queue updates over SSE - (6507785) - 0xdev
- (**baitai**) serve AV1/normalized MP4 variants for content videos - (e961a17) - 0xdev
- (**baitai**) multi-output jobs + dual MP4/AV1 production - (e4ef60d) - 0xdev
- (**baitai**) cancel a pending/processing job (soft cancel) - (a01a78c) - 0xdev
- (**baitai**) ffprobe source specs on video upload + show in the queue - (f21e8df) - 0xdev
- (**baitai**) video transcoding settings UI + codec-aware CRF clamp - (be5fb26) - 0xdev
- (**baitai**) admin Blender render-submit endpoint - (900f68e) - 0xdev
- (**baitai**) wire Blender through worker + worker-plane handler - (ea86b2a) - 0xdev
- (**baitai**) claim_next filters by worker-advertised kinds - (4ee9a6a) - 0xdev
- (**baitai**) blender render tool (wraps blender -b) - (b5bcb8d) - 0xdev
- (**baitai**) Blender job kind + BlenderParams in the contract - (95f7d4f) - 0xdev
- (**baitai**) admin DTO exposes params, output path, per-attempt error_log - (5c9c386) - 0xdev
- (**baitai**) capture encoder stderr + exit + stage on failure - (a8acd4f) - 0xdev
- (**baitai**) per-attempt error_log on jobs (mark_failed_detailed) - (681f743) - 0xdev
- (**baitai**) instance-admin queue endpoint (list jobs + encoder-online + retry) - (8b28632) - 0xdev
- (**baitai**) DB retry + encoder-online probe for the admin queue - (50979aa) - 0xdev
- (**baitai**) transcode + store video variants end-to-end (worker + contract) - (cf95566) - 0xdev
- (**baitai**) carry VideoParams in the job contract - (db63c45) - 0xdev
- (**baitai**) add params_json to baitai_jobs for video settings snapshot - (3856725) - 0xdev
- (**baitai-hub**) worker + admin planes, binary + key CLI - (e28b45e) - 0xdev
- (**baitai-hub**) control plane + key-auth foundation - (93576e9) - 0xdev
- (**baitai-hub**) the hub's job queue (enqueue/claim/report/admin ops) - (364529d) - 0xdev
- (**baitai-hub**) new standalone hub crate — db foundation + key store - (0bcba98) - 0xdev
- (**content**) themes ship component-chrome defaults in the manifest - (bc0396f) - 0xdev
- (**content**) themes ship layout posture defaults in the manifest - (29282f6) - 0xdev
- (**convert**) worker poll loop + image encode + HTTP client - (de367d5) - 0xdev
- (**convert**) sakka-convert worker CLI skeleton - (8f66da9) - 0xdev
- (**convert**) add sakka-convert-types control-plane contract crate - (522df66) - 0xdev
- (**db**) add api_tokens.scope; gate non-user scopes to admins - (e0df3ae) - 0xdev
- (**db**) convert_jobs queue ops — atomic claim, lease, retry - (f770b76) - 0xdev
- (**db**) add convert_jobs queue table (sqlite + pg) - (cde785c) - 0xdev
- (**db**) per-space card_label + accent_color columns - (7ffc42b) - 0xdev
- (**db**) portal data moves to instance settings - (75b90ae) - 0xdev
- (**db**) layout overrides become explicit (presence = overridden) - (65e4eea) - 0xdev
- (**engine**) enforce ROUTE_POLICIES in middleware (double-gated) - (b27489c) - 0xdev
- (**engine**) promote route-auth policy table to a runtime module - (c952892) - 0xdev
- (**engine**) hero-preview fragment endpoint (real partial, sample items) - (b650cb4) - 0xdev
- (**engine**) confine tinymist to the per-space root (spawn seam + rewrite + URI clamp) - (c3f0e3a) - 0xdev
- (**engine**) pure helpers to confine LSP doc URIs and force initialize root - (0dd7b41) - 0xdev
- (**engine**) redeem LSP ticket into a per-space scope and resolve its root - (d579101) - 0xdev
- (**engine**) bind LSP ticket to a space, gate on per-space write role - (4c333b5) - 0xdev
- (**engine**) home hero section type + validation (catalog hero on the home) - (7f49745) - 0xdev
- (**engine**) render the catalog hero on the home; retire the splash partial - (4852183) - 0xdev
- (**engine**) visibility-safe home_hero_feed (spaces + cross-blog recent) - (2e0b0fb) - 0xdev
- (**engine**) FeaturedItem projection for posts and spaces - (8aaba37) - 0xdev
- (**engine**) hero section-type def + select field control - (a2e18e9) - 0xdev
- (**engine**) hero catalog API endpoints - (da77ef6) - 0xdev
- (**engine**) hero style + decorator preview renderers - (dad6498) - 0xdev
- (**engine**) resolve hero sections into view models - (e7d1b9b) - 0xdev
- (**engine**) hero + decorator catalog resolution - (07c4bc9) - 0xdev
- (**engine**) validate hero section enum props - (5ec0284) - 0xdev
- (**engine**) register hero section type + post demand - (75d91af) - 0xdev
- (**engine**) add HeroSpec/HeroDecoratorSpec manifest catalogs - (109bb15) - 0xdev
- (**engine**) collapse post sections into a posts type + section_style - (8dbf7fc) - 0xdev
- (**engine**) render post-sections through the section-style catalog - (0155467) - 0xdev
- (**engine**) section-style catalog GET + tile-preview routes - (f5ba01c) - 0xdev
- (**engine**) GET/PUT/DELETE /api/themes/{name}/sections/{key} + POST section-preview - (e6f436f) - 0xdev
- (**engine**) section preview render fns + generalize wrap_preview_page - (9492408) - 0xdev
- (**engine**) post-section style model + generic partial + editorial built-in - (55c83b0) - 0xdev
- (**engine**) ad-hoc card preview endpoint for live editing - (ba4df0d) - 0xdev
- (**engine**) PUT/DELETE card-style write surface - (d6d925e) - 0xdev
- (**engine**) GET a card style's structure + CSS for the editor - (92f3e9a) - 0xdev
- (**engine**) CardSpec->TOML block serializer + card CSS reader - (bae3ce0) - 0xdev
- (**engine**) marker-block surgery for CMS-managed card styles - (5358ce8) - 0xdev
- (**engine**) home-spaces preview fragment from the real partial - (811f2fe) - 0xdev
- (**engine**) make the home grid + directories catalog-driven - (b15f931) - 0xdev
- (**engine**) live card-style preview endpoint for the picker - (6e61bde) - 0xdev
- (**engine**) catalog-styles API for the card-style picker - (c218be3) - 0xdev
- (**engine**) complete the goo — a custom card_style with the gooey title - (446beb0) - 0xdev
- (**engine**) cover-less spaces render a live theme-nameplate (og PNG opt-in) - (c295404) - 0xdev
- (**engine**) card body slot tags its face + a card_label slot source - (62383dc) - 0xdev
- (**engine**) named CardSpec catalog ([cards.*]) threaded into the home context - (5c271f9) - 0xdev
- (**engine**) card.html renders a body slot from the face + slot effects - (a50f210) - 0xdev
- (**engine**) extend CardSpec — body region, visual source, slot effects - (ffed2bd) - 0xdev
- (**engine**) render the space grid in one uniform card_style - (ed1ed10) - 0xdev
- (**engine**) CARD_STYLES catalog + resolve_presentation (the card face) - (ace249a) - 0xdev
- (**engine**) curated card animation catalog (drift/aurora/shimmer/mesh) - (b5bea42) - 0xdev
- (**engine**) resolve card_visual onto the space card view-model - (0597f46) - 0xdev
- (**engine**) card_source fields + resolve_card_visual - (0fb9b8d) - 0xdev
- (**engine**) card_source + card_animation columns on spaces - (dc51c12) - 0xdev
- (**engine**) feature cover-display mode - (e17c8a5) - 0xdev
- (**engine**) per-space og:card identity image at build time - (40913ac) - 0xdev
- (**engine**) post_editorial section type + catalog entry - (5e77d81) - 0xdev
- (**engine**) expose card_label + accent_color on SpaceView - (ce0821e) - 0xdev
- (**engine**) frame axis + chapter cover_display preset expansion - (1b8ef97) - 0xdev
- (**engine**) accept + validate per-space card_label and accent_color - (1632564) - 0xdev
- (**engine**) thread card_label + accent_color into SpaceConfig - (516227b) - 0xdev
- (**media**) enqueue video transcode jobs on upload + video.* settings - (3fb4ed7) - 0xdev
- (**media**) ffmpeg video transcode (normalize/optimize/AV1/cap) + variant paths - (19baa69) - 0xdev
- (**media**) keep WebP inline, enqueue AVIF/JXL to the convert queue - (f35c81f) - 0xdev
- (**theme**) rune decorator + focus/carousel hero styles - (97c4026) - 0xdev
- (**theme**) generic hero partial + space_index branch + subnav - (24615a4) - 0xdev
- (**theme**) wrap built-in card styles in editor markers - (4515cf2) - 0xdev
- (**theme**) curated card animation effects (drift/aurora/shimmer/mesh) - (55add88) - 0xdev
- (**theme**) feature card renders by visual kind (cover/video/og) - (8b7ac94) - 0xdev
- (**theme**) feature card styles - (379739a) - 0xdev
- (**theme**) feature card branch + per-space og:image meta - (a5a2e97) - 0xdev
- (**theme**) editorial post-section styles - (1b63fe9) - 0xdev
- (**theme**) editorial post-section partial + dispatch - (5ddf17f) - 0xdev
- (**theme**) chapter card styles (panel, plaque, kicker, accent hover) - (95894a5) - 0xdev
- (**theme**) chapter/panel branch in the spaces grid - (9b017df) - 0xdev
- (**themes**) port editorial/terminal/codex section skins to the generic contract - (a6ee922) - 0xdev
- (**web**) portal hero preview via real-partial fragment; drop renderHeroPreview mirror - (be26fe8) - 0xdev
- (**web**) usePreviewFrame — shared preview doc-shell + iframe flow - (6441ff7) - 0xdev
- (**web**) compile-check i18n message keys - (0a982af) - 0xdev
- (**web**) scope-aware SectionsEditor (shared section list + preview) - (6529c4c) - 0xdev
- (**web**) FieldRenderer (one field-type to control mapping) - (aaa0ea6) - 0xdev
- (**web**) shared renderHeroPreview (one hero client-preview render) - (18518dc) - 0xdev
- (**web**) scope editor LSP to the post's space and enable it for per-space writers - (354776d) - 0xdev
- (**web**) first-class home hero editor (galleries, source dropdown, catalog preview) - (7090a5a) - 0xdev
- (**web**) home hero source labels; accept spaces source on the space hero - (d5bc3e5) - 0xdev
- (**web**) hero authoring row + preview in PortalSurface - (80245db) - 0xdev
- (**web**) hero style + decorator galleries - (eac10e0) - 0xdev
- (**web**) generic per-kind param chips + Blender in the queue - (fa31831) - 0xdev
- (**web**) cache-bust the portal preview's theme assets - (af206be) - 0xdev
- (**web**) section_style picker in the space portal editor - (e35aa3c) - 0xdev
- (**web**) live client-side updates + preview for the baitai queue - (cd2b531) - 0xdev
- (**web**) baitai admin queue page (table + dockable detail + retry) - (aa221a5) - 0xdev
- (**web**) section-style editor page + style library - (6ce7d4c) - 0xdev
- (**web**) parameterize the card editing pieces to serve section authoring - (05f392d) - 0xdev
- (**web**) live preview in the card editor - (2cb7e04) - 0xdev
- (**web**) wire the card editor's four panels + constrain the preview - (e933444) - 0xdev
- (**web**) card Effects — pick-and-see gallery applied per zone - (09f28cf) - 0xdev
- (**web**) card Style editor on CodeMirror - (581f308) - 0xdev
- (**web**) card Size panel — aspect-ratio + density presets - (00ee647) - 0xdev
- (**web**) card Structure as a visual zone stack - (f56d238) - 0xdev
- (**web**) plain-language card vocabulary + SegmentedControl - (1cb92ed) - 0xdev
- (**web**) card style library in Components → Cards (tiles + new/duplicate) - (a272e20) - 0xdev
- (**web**) card editor page (structure + CSS + preview + save) - (37f1285) - 0xdev
- (**web**) raw CSS editor surface for a card style - (e5dd1ec) - 0xdev
- (**web**) card structure editor (allowlisted slots form) - (5ba947e) - 0xdev
- (**web**) card-style API client (get/put/delete + allowlist constants) - (c8d0597) - 0xdev
- (**web**) seed theme-editor home preview from the real partial - (85e9ab3) - 0xdev
- (**web**) catalog-sourced card-style gallery picker - (c5cd2d1) - 0xdev
- (**web**) flag that the Portal live preview approximates space cards - (d1af7a8) - 0xdev
- (**web**) card animation picker (pick-by-seeing gallery) - (b14f91b) - 0xdev
- (**web**) card Source control in Presentation (auto/og/video) - (a4ad775) - 0xdev
- (**web**) expose card_source/card_animation on the space API + settings round-trip - (25f7233) - 0xdev
- (**web**) Feature card option in Presentation - (f545e83) - 0xdev
- (**web**) Chapter card option + kicker/accent/frame controls - (5d00e80) - 0xdev
- (**web**) space Portal — scope-aware landing-page editor - (71055bc) - 0xdev
- (**web**) theme workspace surfaces chrome overrides with reset - (b71af75) - 0xdev
- (**web**) component editor shows value sources with per-key reset - (a55cd84) - 0xdev
- (**web**) portal editor edits instance data, previews per theme - (dfd8c42) - 0xdev
- (**web**) Layout page shows value sources with per-field reset - (c8d6f5b) - 0xdev
- (**web**) make Components and Portal reachable again - (92d94aa) - 0xdev
- card_style prop on the homepage spaces section + editor control - (2be4dd7) - 0xdev
- validate space sections, open them to space admins, expose in contract - (ca5837b) - 0xdev
- components API exposes sources and per-key reset - (8ba08b6) - 0xdev
- component chrome resolves theme manifest defaults - (6d63a0a) - 0xdev
- layout API exposes sources and per-field reset - (f614668) - 0xdev
- builder emits per-theme resolved layout CSS - (0961ef3) - 0xdev
- layout cascade resolution (instance -> theme -> builtin) - (0b32d9e) - 0xdev
- card style inherits from the theme - (07f25a9) - 0xdev
- composable per-space card presentation - (58926f1) - 0xdev
#### Bug Fixes
- (**baitai**) gate control-plane submit to existing, in-bounds media - (893d33f) - 0xdev
- (**baitai**) bound hub I/O and the SSE relay against a hostile/slow hub - (12ba885) - 0xdev
- (**baitai**) per-API-key rate limit on the worker plane (security) - (8307343) - 0xdev
- (**baitai**) per-user in-flight job quota to bound queue flooding (security) - (baba0a5) - 0xdev
- (**baitai**) hard timeout on encode/render subprocesses (security) - (92be036) - 0xdev
- (**baitai**) validate engine + media_filename at the boundary (security) - (54d7afd) - 0xdev
- (**baitai**) image encoders report tool-missing vs not-smaller (avif skips when not beneficial) - (c0a2b29) - 0xdev
- (**baitai**) skip non-beneficial jxl variants instead of failing the job - (71fb57f) - 0xdev
- (**baitai**) preserve probe_json on move/migrate, fix canceled badge + av1 crf slider - (1ca967a) - 0xdev
- (**baitai-hub**) harden claim race, quota submits, stop error leakage - (1118130) - 0xdev
- (**changelog**) collapse duplicate sections from legacy bumps - (da2d11e) - 0xdev
- (**deps**) bump git2 0.20.4 -> 0.21.0 for RUSTSEC-2026-0183/0184 - (a27c945) - 0xdev
- (**engine**) map file:/// URIs to absolute paths on Unix - (5c7e1fe) - 0xdev
- (**engine**) route binary LSP frames through the same per-space enforcement - (c64e8a4) - 0xdev
- (**engine**) preview tiles use the theme --bg so dark themes render accurately - (d33e9a1) - 0xdev
- (**engine**) resolve the section/card catalog across the theme inheritance chain - (40e1bf8) - 0xdev
- (**engine**) write card-style files atomically - (03250d0) - 0xdev
- (**engine**) card preview inlines theme CSS instead of linking /static - (927ee0d) - 0xdev
- (**engine**) reject marker injection in card CSS + failure-safe write order - (b3a5e76) - 0xdev
- (**engine**) enforce card_source/card_animation against their catalogs - (38c9d29) - 0xdev
- (**engine**) serve preview tokens for their full TTL, not single-use - (e1e6859) - 0xdev
- (**media**) cap encoder output reads to bound runaway memory - (ac490cf) - 0xdev
- (**media**) bound image decode (pixel-bomb guard) + disable blender autoexec - (8d803a1) - 0xdev
- (**test**) update space-portal spec for the posts/masthead/hero catalog - (c161a2f) - 0xdev
- (**test**) correct hero e2e (real add-chip, post-save rebuild, populated draft check) - (0e18fff) - 0xdev
- (**theme**) scope hero carousel CSS + fix dark-theme rendering - (72833e5) - 0xdev
- (**theme**) dark-theme-safe tokens for hero badge + nav pill - (422ac42) - 0xdev
- (**theme**) pause carousel autoplay under reduced-motion; marquee tap fallback - (f4943f3) - 0xdev
- (**theme**) use a stable dark token for hero panels (dark-theme safe) - (7223107) - 0xdev
- (**theme**) drop unused ::after on animation cards; clarify fs.allow comment - (47a2d4b) - 0xdev
- (**theme**) editorial card stays editorial on hover - (67cec27) - 0xdev
- (**themes**) editorial lead uses column-gap so the feature span stays compact - (9e81c09) - 0xdev
- (**web**) portal hero preview shows skeleton on failed fetch + self-heals - (723afd0) - 0xdev
- (**web**) preview render resolves after the iframe swap - (95e5501) - 0xdev
- (**web**) escape title/bodyClass in preview doc-shell - (f98ea34) - 0xdev
- (**web**) restore space preset thumbnails; stabilize preview cache-bust - (fe6641a) - 0xdev
- (**web**) SectionsEditor re-homes layoutFields visibility + coercion tests - (160cc9a) - 0xdev
- (**web**) FieldRenderer uses ToggleSwitch for booleans (home parity) - (8426d31) - 0xdev
- (**web**) renderHeroPreview renders the hero top-bar when set - (c899073) - 0xdev
- (**web**) resolve per-space LSP permission before editor init (close enable race) - (f3ec6f3) - 0xdev
- (**web**) home hero preview solid sidebar + marquee band; enforce render test - (9894703) - 0xdev
- (**web**) point dev proxies at 127.0.0.1, not localhost - (972ad5e) - 0xdev
- (**web**) correct baitai video poster URL + scoped media paths - (a9528b5) - 0xdev
- (**web**) splitCardCss strips only the managed block it reads - (6b4f1ec) - 0xdev
- (**web**) make the card structure editor keyboard-operable - (8ca3843) - 0xdev
- (**web**) card editor data integrity on save + cross-card navigation - (e474dbf) - 0xdev
- (**web**) card editor switches to edit mode in place after first save - (b5ab117) - 0xdev
- (**web**) keep deco style-injection in lockstep with the rendered layers - (abef757) - 0xdev
- (**web**) card preview frame auto-sizes to content (no scroll overflow) - (cd3cc19) - 0xdev
- (**web**) card default-style picker is catalog-driven (drop stale enum) - (bcd7ab1) - 0xdev
- (**web**) theme-editor home preview uses the universal card contract - (cbffdd7) - 0xdev
- (**web**) component editor back target + e2e ported to the cascade contract - (4a57b33) - 0xdev
- (**web**) cap the Reading Width slider at Content Max Width - (dd10a66) - 0xdev
- (**web**) use relative asset URLs in the portal preview document - (3089455) - 0xdev
- (**web**) portal preview goes through the nonce-injecting endpoint - (6383c49) - 0xdev
- (**web**) drop the house/room metaphor from shell copy - (e922abb) - 0xdev
- harden the card-style preview surface - (a5d8ffe) - 0xdev
- server-side Portal preview rendered a non-existent template - (6de9d90) - 0xdev
- portal edits land in the store the build reads - (712551e) - 0xdev
- repair the Layout settings - (a6614ce) - 0xdev
- restore the registration settings surface - (2a6d85f) - 0xdev
#### Performance Improvements
- (**engine**) compute home post/space lists once per render - (3c83e68) - 0xdev
- (**engine**) cache the parsed template engine for live preview - (e6904a8) - 0xdev
#### Documentation
- (**baitai**) hub operator guide + clarify worker cutover flags - (39eaeeb) - 0xdev
- (**baitai**) README + JobKind doc reflect shipped video support - (9647312) - 0xdev
- (**convert**) document wire DTOs, JXL quality placeholder, and cjxl requirement - (171af8e) - 0xdev
- (**convert**) operator guide + verification notes - (84c1e08) - 0xdev
- (**engine**) correct auth-level + card-preview-test comments for middleware gating - (eb041ae) - 0xdev
- (**engine**) correct hero-preview Auth-gate rationale - (74d22b5) - 0xdev
- (**engine**) fix lsp_tickets field comment (value is LspTicket, not Instant) - (d1a93a5) - 0xdev
- (**engine**) document hero enum validation + flag home/space hero name collision - (3e03144) - 0xdev
#### Tests
- (**engine**) re-home space-RBAC unit tests onto the HTTP level - (5b3ff46) - 0xdev
- (**engine**) retarget admin RBAC regression guards at the policy table - (7583952) - 0xdev
- (**engine**) key route-coverage tests on (method, path) - (da6f9bb) - 0xdev
- (**engine**) trim unused policy imports in auth_enforcement - (f00393d) - 0xdev
- (**engine**) mark POST /auth/lsp-ticket HandlerGated (per-space write gate) - (ed42f2f) - 0xdev
- (**engine**) HTTP-level witness for GET /media private-file filter - (088f3aa) - 0xdev
- (**engine**) mark dynamic gates HandlerGated + lock behavioral coverage - (6dcf3d5) - 0xdev
- (**engine**) keep git content-read routes Auth (multi-gate, not SpaceRead) - (2caab61) - 0xdev
- (**engine**) relabel global-admin + per-space routes to true levels - (48e822c) - 0xdev
- (**engine**) extend AuthLevel with space + handler-gated levels - (c67688a) - 0xdev
- (**engine**) assert LSP rootUri is well-formed (catches \\?\ leak) - (c5e0027) - 0xdev
- (**engine**) pin LSP URI-containment symlink-escape contract - (a699f3f) - 0xdev
- (**engine**) tighten LSP ticket redemption assertion; clarify scope error - (0118bfc) - 0xdev
- (**engine**) home hero limit bounds rejected (0/101) and accepted (50) - (f3b0a3c) - 0xdev
- (**engine**) restore catalog field-name allowlist incl. hero fields - (a5ee14d) - 0xdev
- (**engine**) pin the card allowlists to their TypeScript mirror - (51ac745) - 0xdev
- (**engine**) card_source validation test follows the populated catalog - (af9bb09) - 0xdev
- (**web**) assert hero section's real props reach the fragment endpoint - (e315529) - 0xdev
- (**web**) @heavy e2e for per-space scoped editor LSP - (4c72eea) - 0xdev
- (**web**) e2e home hero workflow + draft exclusion - (05fdc24) - 0xdev
- (**web**) enable card-identity @heavy e2e; drop superseded Chapter test - (ca32b8c) - 0xdev
- (**web**) align space-portal e2e with the collapsed posts model - (033e71c) - 0xdev
- (**web**) e2e hero authoring round-trip + draft exclusion - (749eefa) - 0xdev
- (**web**) drop dead web/dist copy from the e2e fixture (frontend is embedded) - (1193a6b) - 0xdev
- (**web**) align PortalSurface tests with the collapsed posts model - (9cae57c) - 0xdev
- (**web**) e2e for the baitai admin queue (render, diagnostics, retry round-trip) - (154861d) - 0xdev
- (**web**) cover grain-only and hidden-grain edges for domDecoLayers - (3e02d24) - 0xdev
- (**web**) e2e — author a Chapter-like card, see it in the catalog, persist - (5612b96) - 0xdev
- (**web**) retarget the card-identity e2e specs to the universal partial - (68d90fb) - 0xdev
- (**web**) card-identity animation source e2e - (22be279) - 0xdev
- (**web**) card-identity source axis e2e (og overrides cover) - (0891513) - 0xdev
- (**web**) card-identity floor e2e (feature card + per-space og:card) - (b0289d9) - 0xdev
- (**web**) chapter + editorial card-pattern vitest + e2e - (871051b) - 0xdev
- (**web**) space Portal e2e — full edit/save/persist loop - (eafeac9) - 0xdev
#### Build system
- move cargo profiles to workspace root + slim dev debuginfo - (2e935b1) - 0xdev
#### Refactoring
- (**baitai**) move admin contract DTOs to the shared baitai-types crate - (9696816) - 0xdev
- (**baitai**) rename convert subsystem to baitai (crates, queue, contract, routes, scope) - (379f79d) - 0xdev
- (**engine**) drop redundant in-handler admin gates in media/baitai admin - (6f767fb) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin content mgmt - (087d009) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin security/users - (7ef4e63) - 0xdev
- (**engine**) drop redundant in-handler admin gates in lib/components/portal - (dcac9dc) - 0xdev
- (**engine**) drop redundant in-handler admin gates in content/settings core - (b6f7061) - 0xdev
- (**engine**) drop redundant in-handler admin gates in themes (middleware enforces) - (b949c3c) - 0xdev
- (**engine**) drop redundant in-handler space gates (middleware enforces) - (79f5ec8) - 0xdev
- (**engine**) dedup LSP rootUri via shared path_to_file_uri; reject file:// authority - (d28690c) - 0xdev
- (**engine**) render hero from FeaturedItem; resolve_hero by key - (f73711a) - 0xdev
- (**engine**) HeroMode::as_str() replaces Debug-format at 4 sites - (8fb6a82) - 0xdev
- (**engine**) retire the unused layout_*.html partials and their CSS - (c16a1ab) - 0xdev
- (**engine**) retire the bespoke section_post_*.html partials - (17e1aad) - 0xdev
- (**engine**) rename validate_card_key → validate_style_key - (42c4fe3) - 0xdev
- (**engine**) delete the render-dead cover_display / card_custom plumbing - (5db519d) - 0xdev
- (**engine**) render the directory pages through the universal CardSpec partial - (8d70765) - 0xdev
- (**engine**) render the minimal card via the universal CardSpec partial - (45b71e7) - 0xdev
- (**engine**) render the dominant card via the universal CardSpec partial - (211c5de) - 0xdev
- (**engine**) render the gallery card via the universal CardSpec partial - (1bdb866) - 0xdev
- (**engine**) render the chapter card via the universal CardSpec partial - (8de948a) - 0xdev
- (**theme**) delete the dead bespoke card CSS superseded by the partial - (c20ae0c) - 0xdev
- (**web**) localize shared UI primitive defaults and labels - (2e16057) - 0xdev
- (**web**) localize shared UI primitives - (e44325b) - 0xdev
- (**web**) localize editor blocks and shared modals/galleries - (3b4006f) - 0xdev
- (**web**) localize the admin pages - (46ab86f) - 0xdev
- (**web**) SectionsEditor renders through usePreviewFrame - (756b54d) - 0xdev
- (**web**) localize the kanri admin shell - (0f8d756) - 0xdev
- (**web**) localize settings, theme, and component-editor panels - (d83de2f) - 0xdev
- (**web**) FixturePreview renders through usePreviewFrame - (aeccf70) - 0xdev
- (**web**) localize content, library, and card-editor components - (b929da6) - 0xdev
- (**web**) localize the content filter bar - (1803871) - 0xdev
- (**web**) HomeSectionsPage delegates sections to SectionsEditor - (e4bfa7a) - 0xdev
- (**web**) PortalSurface delegates to SectionsEditor - (b1837c7) - 0xdev
- (**web**) extract useStyleEditor from the card + section editors - (6820b16) - 0xdev
- (**web**) effects panel reuses SegmentedControl + stable target - (e4372d9) - 0xdev
- (**web**) card editor on UiEditor panel rail (Structure/Style/Effects) - (4af97c7) - 0xdev
- (**web**) card structure editor uses OptionSelect + icon buttons - (dbd286b) - 0xdev
- (**web**) drop Components from the global nav rail - (872adb1) - 0xdev
- (**web**) Presentation keeps card identity; Portal owns page layout - (1a38096) - 0xdev
- dissolve render-dead per-space card-style columns - (eef62d6) - 0xdev
#### Miscellaneous Chores
- (**deps**) swap cookie-chain exemptions for trusted audits - (89735f9) - 0xdev
- (**deps**) vet-exempt the ureq-3 cookie chain - (78e5c71) - 0xdev
- (**supply-chain**) certify wait-timeout 0.2.1 safe-to-deploy - (9f1ea47) - 0xdev
- (**version**) 1.0.0-rc.12 - (98d11e4) - 0xdev
- (**web**) bump vite to 7.3.5 + force js-yaml >=4.2.0 (security) - (b27912c) - 0xdev
- clear feature-card-removal leftovers - (639ebbf) - 0xdev
- drop the stale tracked engine/themes/default artifact - (2d4804f) - 0xdev
#### Style
- (**web**) card-style tiles use admin tokens (dark mode) - (a9ada58) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.11 - (369e61c) - 0xdev
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## 1.0.0-rc.15 - 2026-10-17
#### Bug Fixes
- (**ci**) quote the Tinymist CI compatibility command - (76893e6) - 0xdev
#### Documentation
- say the theme manifest maps slots to containers - (6bc2071) - 0xdev
- drop plan stage and item labels from comments - (1bb367e) - 0xdev
- state the facts in comments that only pointed elsewhere - (d188bcb) - 0xdev
- state the facts in comments that named tasks or design docs - (09309f6) - 0xdev

- - -

## 1.0.0-rc.14 - 2026-10-17
#### Features
- (**engine**) add bench recipe for criterion benchmarks - (d48c0ff) - 0xdev
- (**engine**) budget reputation-provider calls against the published allowance - (dc5cc56) - 0xdev
- (**engine**) carry Tor/VPN blocklists across an IP-reputation checker rebuild - (629c150) - 0xdev
- (**engine**) reputation settings hot-apply to the running checker - (4b2ee46) - 0xdev
- (**engine**) IP-reputation checker is swappable at runtime - (80cae57) - 0xdev
- (**engine**) block log gains a 24h hourly ring and a last-block record - (5f26cb0) - 0xdev
- (**engine**) one home posts partial serves all three type names - (d5cf2ac) - 0xdev
- (**engine**) unified posts rendering with per-source default headings - (ce7a876) - 0xdev
- (**engine**) one posts section type with a source, legacy names aliased - (60e4b3d) - 0xdev
- (**engine**) sakka theme migrate rewrites legacy Tera syntax in user themes - (388ff60) - 0xdev
- (**engine**) instance admins set a space's delegation ceiling over HTTP - (4589ec4) - 0xdev
- (**engine**) admin bar style setting is the reader bar's instance default - (69093c1) - 0xdev
- (**engine**) write-only instance secrets endpoints - (32eab1b) - 0xdev
- (**engine**) space-scoped settings endpoint - (5c7a128) - 0xdev
- (**engine**) instance + user scoped settings endpoints - (9b37ad6) - 0xdev
- (**engine**) scoped settings apply engine with restart metadata - (1aad275) - 0xdev
- (**engine**) scoped settings read engine - (e942f1f) - 0xdev
- (**engine**) manifest validation engine - (25cc325) - 0xdev
- (**engine**) manifest user + space inventories - (505a967) - 0xdev
- (**engine**) settings manifest types + instance inventory - (f4c0f56) - 0xdev
- (**web**) unify settings rows and inline persistence - (007d5e5) - 0xdev
- (**web**) SettingRow, one manifest-driven row with inline commit state - (455cf69) - 0xdev
- (**web**) settings.fields i18n keys with coverage test - (97eb905) - 0xdev
- (**web**) useSettingCommit with revert, undo and confirm - (a86f265) - 0xdev
- (**web**) settings manifest, scope and rebuild helpers - (1a72d34) - 0xdev
- (**web**) the firewall hero reports a layer that is on but enforcing nothing - (8bfe007) - 0xdev
- (**web**) firewall automated tab — instant-apply levels, categories, country rules - (333fca6) - 0xdev
- (**web**) firewall rules tab — unified lazy list with per-row verdict - (9d87a45) - 0xdev
- (**web**) firewall dashboard tab - cockpit telemetry + three-state layers - (0c1138f) - 0xdev
- (**web**) localize the unified Logs page - (0979722) - 0xdev
- (**web**) LogsPage merges audit/firewall/honeypot/encode into one filterable feed - (cba7b97) - 0xdev
- (**web**) LogFeed component with inline-expandable typed detail rows - (2ae4b32) - 0xdev
- (**web**) LogEntry model and source adapters for audit/firewall/honeypot/encode - (e0a54d9) - 0xdev
- (**web**) add MultiSelect, a reusable multi-value filter dropdown - (6ceca9e) - 0xdev
- (**web**) require a response contract on every request() call - (1bd72be) - 0xdev
- (**web**) useAuth accepts a drifted auth/me in production builds - (91f5706) - 0xdev
- (**web**) dev-throw/prod-log response-contract policy with noContent and unvalidated sentinels - (65930f6) - 0xdev
- (**web**) posts section edits as a stream or a shelf - (ec8c1e8) - 0xdev
- (**web**) '/' focuses the settings search box - (7e3f4be) - 0xdev
- (**web**) accessible ToggleSwitch and FormField association - (f4c955e) - 0xdev
- (**web**) editor settings as a full page on the settings shell - (29f4560) - 0xdev
- (**web**) branding settings own the site identity scalars - (e999dd7) - 0xdev
- (**web**) admin settings hub on the settings shell - (87a219f) - 0xdev
- (**web**) settings search index with manifest parity gates - (e5aa7e1) - 0xdev
- (**web**) SettingsShell and settings search components - (a679cd5) - 0xdev
- (**web**) one save footer for kanri space settings via a multi-registrant save context - (26b0c12) - 0xdev
- (**web**) write-only SecretInput driven by secrets_set, adopted for integrations - (bdecb5d) - 0xdev
- (**web**) RadioCardGroup — accessible card-style radio selection - (8d00c07) - 0xdev
- (**web**) surface restart-required settings with a warning badge and post-save notice - (82b3022) - 0xdev
- (**web**) scoped settings client with legacy adapters - (7525b4a) - 0xdev
- integrate editable sites and confined compilation - (5411555) - 0xdev
- add themed section pages with scoped customization - (d4ca8f6) - 0xdev
- add encoding recipes and stream protected outputs - (92407aa) - 0xdev
- integrate space policies and appearance editors - (a7a8206) - 0xdev
- enforce and observe crawler policies - (f7f57dd) - 0xdev
- render theme gallery from validated palette metadata - (6eb8bce) - 0xdev
- the firewall dashboard shows which provider is holding back, and why - (2b9048b) - 0xdev
- firewall status distinguishes an empty blocklist from off - (344f687) - 0xdev
- firewall status carries 24h telemetry; allow/blocklists paginate - (363de93) - 0xdev
- validate page, remix, library, bundle, and build API responses - (aa704db) - 0xdev
- validate auth, passkey, TOTP, and OIDC API responses - (3a71124) - 0xdev
- validate git, version, and remote API responses - (7005384) - 0xdev
- validate user, permission, membership, and invitation API responses - (9624ebb) - 0xdev
- validate firewall, honeypot, audit, and crawler API responses - (e041fc1) - 0xdev
- validate scoped-settings API responses - (2973ddd) - 0xdev
- validate theme catalog, component, layout, and addon API responses - (802467e) - 0xdev
- validate theme file, token, structure, and appearance API responses - (47e490e) - 0xdev
- validate media and stats API responses - (ee34b2b) - 0xdev
- validate post, category, trash, and tag API responses - (686939f) - 0xdev
- validate spaces and portal API responses against generated contracts - (11a42e7) - 0xdev
- totp status reports when two-factor was configured - (8d05794) - 0xdev
- users set their display name from the profile page - (bca750f) - 0xdev
- emit settings manifest through the api codegen chain - (b61ab90) - 0xdev
#### Bug Fixes
- (**ci**) run both schema emitters so the settings manifest drift gate is real - (7003943) - 0xdev
- (**engine**) tell a rate-limited provider apart from a broken one - (3a4a0da) - 0xdev
- (**engine**) stop capping a blocklist download at the provider timeout - (97f7fde) - 0xdev
- (**engine**) stop a reputation-provider outage from parking a thread per IP - (425ef66) - 0xdev
- (**engine**) correct the VPN-list guard's rationale, log via tracing - (8247128) - 0xdev
- (**engine**) fix the dead X4BNet VPN list URL, guard against empty fetches - (ce5ee13) - 0xdev
- (**engine**) stop the coalescing rebuild from dropping a queued caller's write - (08c5e3b) - 0xdev
- (**engine**) cap a post's version-history page - (f4bcfba) - 0xdev
- (**engine**) coalesce IP-reputation rebuilds to close a cancellation gap - (f872deb) - 0xdev
- (**engine**) bound and offload blocking IP-reputation HTTP calls - (bdfb100) - 0xdev
- (**engine**) serialize IP-reputation checker rebuilds - (56ff870) - 0xdev
- (**engine**) saturate requeued block-occurrence counts, document record_block_at ordering assumption - (57cd4ac) - 0xdev
- (**engine**) stop leaking firewall posture from public settings read - (bcc7771) - 0xdev
- (**engine**) re-queue failed block-flush writes, don't drop them - (1d4e109) - 0xdev
- (**engine**) flush block events as occurrence deltas, not re-sent snapshots - (ba45f53) - 0xdev
- (**engine**) reputation hot-apply covers secrets, import, DB errors - (b675a29) - 0xdev
- (**engine**) posts section validates its source at the write boundary - (5d1ede9) - 0xdev
- (**engine**) home sections preview no longer needs every theme site-wide - (ba6b118) - 0xdev
- (**engine**) build results report which themes were excluded, and why - (929c139) - 0xdev
- (**engine**) theme migrate rewrites only inside Tera expressions - (e7a6dc5) - 0xdev
- (**engine**) scaffold prune logs what it removes - (39ff94c) - 0xdev
- (**engine**) scaffold restore prunes files the scaffold no longer ships - (aa175f8) - 0xdev
- (**engine**) dangling theme assignments fall back to the default theme - (f90201c) - 0xdev
- (**engine**) a broken theme no longer kills the whole site build - (79b85d1) - 0xdev
- (**engine**) logo falls back to medium width when size is unset - (648dd56) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) mac_config becomes admin-readable policy instead of a write-only secret - (e5fcd51) - 0xdev
- (**engine**) clear space cover_remix_id on zero, matching the wire contract - (8b84aee) - 0xdev
- (**engine**) accept the legacy 1/0 boolean vocabulary for user preferences - (e15c690) - 0xdev
- (**engine**) accept empty default_visibility as unset in the settings manifest - (95d21c5) - 0xdev
- (**engine**) tighten settings import validation parity - (f93bf16) - 0xdev
- (**engine**) settings export v2 carries non-manifest config in a tolerant extra map - (b89158a) - 0xdev
- (**engine**) settings export v2 excludes secrets and covers TOML infra keys - (08800ae) - 0xdev
- (**engine**) trigger commit and rebuild after space settings patch - (3156c82) - 0xdev
- (**engine**) require space visibility at validation, closing a theme partial-write window - (f6f3110) - 0xdev
- (**engine**) correct manifest pref types to match wire reality - (cffd0cf) - 0xdev
- (**web**) preserve preview width edits during resize - (2aeaa64) - 0xdev
- (**web**) precompile locales without glob dependencies - (8a42a58) - 0xdev
- (**web**) unify scoped settings and save feedback - (574f0b4) - 0xdev
- (**web**) improve shared control sizing and accessibility - (1b2b4a0) - 0xdev
- (**web**) settings coverage test asserts strings, migration warns - (f227500) - 0xdev
- (**web**) useSettingCommit guards every entry point, hooks run after save - (4ea00cb) - 0xdev
- (**web**) a blocklist that failed to load reads "Not blocking", not "Not configured" - (2d0e079) - 0xdev
- (**web**) label the add-rule modal's ip and note inputs - (8d60dd8) - 0xdev
- (**web**) firewall rules cache race + missing ARIA labels - (4fe73f7) - 0xdev
- (**web**) custom threshold stepper disables while committing; relink search index to Automated tab - (cd9496b) - 0xdev
- (**web**) reconcile firewall rule flips with server truth - (60cc400) - 0xdev
- (**web**) firewall kill switch is optimistic; dashboard tests unmount - (29af450) - 0xdev
- (**web**) read timezone-less log timestamps as UTC and format honeypot first-seen - (3c7708b) - 0xdev
- (**web**) posts pickers request the full 500-post ceiling - (482fc16) - 0xdev
- (**web**) slash hotkey works on layouts where / needs Shift - (a8f5cc3) - 0xdev
- (**web**) settings review carries — race, ARIA, dead handler, escaping - (08ab620) - 0xdev
- (**web**) quick settings popover no longer closes on its own opening click - (2aa20ac) - 0xdev
- (**web**) branding save rebuilds the public site - (f1197da) - 0xdev
- (**web**) editor settings jump opens the Advanced disclosure to land - (7da851b) - 0xdev
- (**web**) unset logo position and size read as Default, not None - (a4156dc) - 0xdev
- (**web**) drop bot protection's internal title now that the hub header carries it - (3c824e8) - 0xdev
- (**web**) search index gates both directions and routes cross-page jumps - (01a3262) - 0xdev
- (**web**) settings search matches section labels and stops advertising unwired shortcuts - (56fc87a) - 0xdev
- (**web**) kanri presentation discard reverts to server state, not the stale mount prop - (85be8fb) - 0xdev
- (**web**) kanri presentation edits revert on discard like the rest of the footer - (521ac76) - 0xdev
- (**web**) drop the duplicated custom-flag count line - (7193a68) - 0xdev
- (**web**) restore tier-card fidelity — custom detail, default annotation, orange badge - (1b2a249) - 0xdev
- (**web**) render RadioCardGroup detail outside the radio button, matching the source design - (d156727) - 0xdev
- (**web**) neutral page-mode badge and secrets-only restart-reset assertion - (a4f4385) - 0xdev
- (**web**) render SectionCard subtitle, description, and actions that callers already pass - (603a9cc) - 0xdev
- (**web**) read integrations settings from their real runtime-settings keys - (3270219) - 0xdev
- (**web**) send the GeoIP database path when saving integrations - (0ed92fa) - 0xdev
- recover failed previews without weakening isolation - (a966830) - 0xdev
- preserve preview controls behind opaque iframe isolation - (c1e4c35) - 0xdev
- reclaim idle limiter buckets without blocking async workers - (fa5d4a7) - 0xdev
- bind OIDC flows to their originating browser - (0b083c5) - 0xdev
- update Ammonia for case-insensitive CSS URLs - (aeca227) - 0xdev
- keep staged binaries out of runtime image layers - (c3eeafc) - 0xdev
- accept CRLF frontmatter in content files - (4b5f663) - 0xdev
- make container builds and compiler startup portable - (6cd12e9) - 0xdev
- replace vulnerable Stylelint glob dependencies - (f8d56f7) - 0xdev
- update runtime dependencies and complete delta audits - (833512d) - 0xdev
- publish complete immutable site generations - (ec5341b) - 0xdev
- update h2 and record reviewed Rust dependency deltas - (efa748a) - 0xdev
- exclude private posts from public content graphs - (82afccc) - 0xdev
- store portal server previews outside public output - (5c4fc1b) - 0xdev
- align post timestamps and responsive table actions - (897222d) - 0xdev
- finish editor recovery and private duplication - (b2ea2ab) - 0xdev
- clarify access policies and audit identities - (1a6fa2f) - 0xdev
- negative pagination limits no longer disable the cap - (5064bba) - 0xdev
- clamp negative pagination limits instead of only capping above - (e5009bf) - 0xdev
- validate the profile PATCH response against its generated schema - (981bfc8) - 0xdev
- share the hub attempt-failure type and cover the preview render path - (a8dd955) - 0xdev
- keep the lsp resolution doc on its function and pin the auth-theme wire key - (0403924) - 0xdev
- block-event reason is a closed enum in the contract - (2ca20c9) - 0xdev
- close the component-source and finding-severity contracts, keep heroPreview string-safe - (3044d20) - 0xdev
- display names reject bidi override characters and surface server errors - (c064fc6) - 0xdev
#### Performance Improvements
- (**engine**) only offload a reputation check that can actually block - (886ae90) - 0xdev
#### Documentation
- (**engine**) correct the history-limit comment to match the clamp - (6ca0465) - 0xdev
- (**engine**) own the reputation check's fail-open decision in the comment - (9b3aa02) - 0xdev
- (**engine**) sharpen the pagination clamp's rationale and mark it must-use - (4f8010f) - 0xdev
- (**engine**) migrate test comment states the corruption cases directly - (fd3c78c) - 0xdev
#### Tests
- (**engine**) assert the Tor/VPN carry tests install a new checker - (a1e22ae) - 0xdev
- (**engine**) prove update_portal_config leaves header/footer alone when omitted - (d865c2b) - 0xdev
- (**engine**) drive the settings round-trip gate through the real handlers - (9846f6c) - 0xdev
- (**engine**) settings manifest parity gates - (ca5f2b3) - 0xdev
- (**engine**) cover Float/Int in settings validation - (2fb2a21) - 0xdev
- (**web**) await role persistence and scope added sections - (5075762) - 0xdev
- (**web**) isolate shared browser fixture state - (a87ad61) - 0xdev
- (**web**) keep the firewall page's status fixture in step with the dashboard's - (f8ee1a0) - 0xdev
- (**web**) cover removing a firewall rule through the UI - (357027f) - 0xdev
- (**web**) firewall e2e — three tabs, instant apply, verdict flip, three-state hero - (8d61935) - 0xdev
- (**web**) e2e drives the unified Logs page - (c9cd71f) - 0xdev
- (**web**) cover the logs action-failure path and drop the dead subtitle prop - (04933a8) - 0xdev
- (**web**) allowlist reason names the error-body raw-fetch sites too - (d9cb5c6) - 0xdev
- (**web**) quick-edit posts mock carries the full PostEntry contract - (8a94466) - 0xdev
- (**web**) scope the contract-guard claim and harden the canary shape - (7732fd7) - 0xdev
- (**web**) e2e page fixture fails specs on contract-validation console errors - (b86f326) - 0xdev
- (**web**) pin the direct-fetch allowlist - (721cc34) - 0xdev
- (**web**) pin the posts-body scope guard and mode-switch preservation - (17d3978) - 0xdev
- (**web**) e2e covers the posts section stream-and-shelf flow - (4644f08) - 0xdev
- (**web**) e2e raises role ceilings through the new admin endpoint - (49148eb) - 0xdev
- (**web**) settings specs assert headings, not ambiguous text matches - (c1510a9) - 0xdev
- (**web**) card specs write space settings through the scoped PATCH - (babf667) - 0xdev
- (**web**) hero section row label is 'Hero', not 'Hero Banner' - (5c9740a) - 0xdev
- (**web**) e2e specs catch up with switch roles, shell rail, and sections editor - (d0905c3) - 0xdev
- (**web**) e2e bootstrap raises the role ceiling before its space-admin grant - (d334e2d) - 0xdev
- verify publication and restore browser fixture state - (c69f6d6) - 0xdev
- invitation counts asserted page-independent under negative limits - (b8d4773) - 0xdev
#### Refactoring
- (**engine**) extract shared page-window clamp helper - (84aa1b8) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) replace monolithic settings PUT and preferences handler with scoped settings API - (8bea725) - 0xdev
- (**web**) derive the firewall types from the generated contract - (eee85fc) - 0xdev
- (**web**) drag the honeypot list out to Logs - (50788b1) - 0xdev
- (**web**) sweep the now-dead firewall status fetch after the log removal - (05acfac) - 0xdev
- (**web**) drag the firewall connection log out to Logs - (f939497) - 0xdev
- (**web**) route /admin/logs and fold the audit page into it - (76d972f) - 0xdev
- (**web**) one guard for the home posts-body handoff - (31fa1db) - 0xdev
- (**web**) settings polish — error banner, card descriptions, honest tests - (78a4a6a) - 0xdev
- (**web**) profile on the shared components with full localization - (5b3c490) - 0xdev
- (**web**) quick settings popover replaces the editor settings dialog - (e7dce4b) - 0xdev
- (**web**) bot protection joins the settings hub with redirects - (c392f25) - 0xdev
- (**web**) MFA mode rows on SegmentedControl - (80c2a39) - 0xdev
- (**web**) NumberStepper for the settings number inputs - (71498b0) - 0xdev
- (**web**) shared ToggleSwitch across content, git, and media settings - (5858f5a) - 0xdev
- (**web**) bot protection tiers on RadioCardGroup, flags on ToggleSwitch - (426d0f9) - 0xdev
- (**web**) align ConfirmModal to its callers' API and replace native confirms in settings surfaces - (f4fdf4c) - 0xdev
- extract section preview API helpers - (22d9e7c) - 0xdev
- extract preview fixtures and API unit tests - (5dbcab1) - 0xdev
- separate server administration from CLI commands - (0f0ffbd) - 0xdev
- move invitation tests into a child module - (eaf0737) - 0xdev
- split settings tests by topic - (240a5f5) - 0xdev
- extract settings manifest unit tests - (5d3ae88) - 0xdev
- extract scoped settings test modules - (e36037d) - 0xdev
- extract API routes and build client - (e76f24b) - 0xdev
- extract space API tests into a child module - (2a100f9) - 0xdev
- separate page rendering and schema tests by topic - (d8d1895) - 0xdev
- separate template regression tests - (4691a3c) - 0xdev
- extract API regression tests - (504089a) - 0xdev
- extract public post card projections - (e036ec9) - 0xdev
- group post regressions by behavior - (66d7775) - 0xdev
- separate post mutations and metadata - (815bd63) - 0xdev
- extract blog and wiki article rendering - (d5ec89b) - 0xdev
- extract shared interaction styles - (e1c6bee) - 0xdev
- separate page routes and renderer tests - (1a5e1bc) - 0xdev
- remove the unused standalone async build entrypoint - (49cc69d) - 0xdev
- extract content graph tests - (fb87fc6) - 0xdev
- extract component fixtures and regression tests - (bc68e6f) - 0xdev
- extract portal tests and shared API request helper - (12f8376) - 0xdev
- separate build and server responsibilities - (ca7719a) - 0xdev
- extract encoding admin and local storage tests - (2f6bdb2) - 0xdev
- extract post API tests into a child module - (230b5c5) - 0xdev
- separate editor controller and LSP tests - (22dd799) - 0xdev
- extract theme catalog and CSS test modules - (01842e8) - 0xdev
- extract the IP-reputation checker builder from server startup - (d829e2f) - 0xdev
- bound the honeypot admin list explicitly - (387ec4c) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.14 - (88159b6) - 0xdev
- (**web**) explain Option widening in code terms in comments and test names - (929df5b) - 0xdev
- format the Rust workspace - (6e1ad39) - 0xdev
- update vulnerable dependencies and release checks - (2378efa) - 0xdev
- update the vendored exclude script - (fefe143) - 0xdev
- update vendored exclude script - (6bde1ad) - 0xdev
- merge settings row and commit model - (9305f6e) - 0xdev
- refresh vendored just exclude - (efe253d) - 0xdev
- vendor just exclude for analyzer worktree exclusions - (1370eeb) - 0xdev
- ignore worktree copies in search and language servers - (5950840) - 0xdev
- gitignore .docs-vault.json - (7831ad1) - 0xdev

- - -

## 1.0.0-rc.13 - 2026-07-14
#### Features
- (**engine**) confine blender render (sandbox slice 2) - (6471450) - 0xdev
- (**engine**) confine render subprocesses (sandbox slice 1, clean tools) - (4cbee73) - 0xdev
- (**engine**) backdrop layer - top artwork that bleeds into the page - (cf30524) - 0xdev
- (**engine**) section field schema carries grouping + control hints - (4d30903) - 0xdev
- (**engine**) plumb home section layout to a data-layout attribute - (4f52449) - 0xdev
- (**engine**) POST /home-sections/render — 1:1 home preview token - (e45fb69) - 0xdev
- (**engine**) render_home_preview — full home from unsaved sections+chrome, forced mode - (fddf2fb) - 0xdev
- (**theme**) post-card layout arrangements for home sections - (fbf12cf) - 0xdev
- (**theme**) space-card layout arrangements + list/masonry normalization - (7da3241) - 0xdev
- (**web**) adopt eslint (essential tier) and fix its findings - (3980b69) - 0xdev
- (**web**) Backdrop section in the theme editor's Background panel - (b6e99ee) - 0xdev
- (**web**) sections editor renders schema field groups - (b790bc8) - 0xdev
- (**web**) card-style picker becomes a trigger + full-screen modal - (b92796e) - 0xdev
- (**web**) EditorDialog gains a full-screen size - (7f0daf6) - 0xdev
- (**web**) number fields use an admin-styled stepper, not the native spinner - (be3a84b) - 0xdev
- (**web**) theme-token lint catches white keyword + raw accent hexes - (e22141f) - 0xdev
- (**web**) card-style picker shows whole card scaled to fit - (739ec81) - 0xdev
- (**web**) home portal preview renders 1:1 via /home-sections/render - (14a2dc0) - 0xdev
- (**web**) renderHomePreview client + usePreviewFrame.renderToken - (227d32b) - 0xdev
- (**web**) FixturePreview in-preview toggle + theme-editor mode control - (f3d0912) - 0xdev
- (**web**) picker preview galleries follow admin dark mode - (ffc96b9) - 0xdev
- (**web**) catch raw grays in scoped <style>, sweep chrome to tokens - (7155193) - 0xdev
- (**web**) dark-mode portal editor chrome + reactive live preview - (1febbda) - 0xdev
#### Bug Fixes
- (**engine**) sign private media URLs on the S3 backend - (b1b5575) - 0xdev
- (**engine**) extend the IP firewall and rate limit to the public surface - (c2c18c9) - 0xdev
- (**engine**) resolve the real client IP across all firewall consumers - (f66c462) - 0xdev
- (**engine**) derive stored media Content-Type from the validated extension - (2b306fc) - 0xdev
- (**engine**) floor admin-WAN MFA to Required even when policy says Exempt - (9fc8f63) - 0xdev
- (**engine**) enforce the admin-WAN MFA floor on OIDC login - (287ad48) - 0xdev
- (**engine**) revoke DB sessions on password change and admin reset - (51430a2) - 0xdev
- (**engine**) roll back a media upload when its row insert fails - (e4bfcf0) - 0xdev
- (**engine**) gate private .webp/.avif originals in the media serve path - (b12af9d) - 0xdev
- (**engine**) validate category color at the write boundary - (c510f96) - 0xdev
- (**engine**) default-deny the tinymist LSP proxy to an editor allow-list - (ea40096) - 0xdev
- (**engine**) close user-CSS addon sandbox bypasses - (9b8461b) - 0xdev
- (**engine**) close RBAC gaps from the Phase 2 audit - (8797716) - 0xdev
- (**engine**) harden admin bootstrap, invitation redemption, and setup - (3d38299) - 0xdev
- (**engine**) cap the regenerable variant cache to bound disk growth - (d368cac) - 0xdev
- (**engine**) harden baitai job-submit against backend spoofing and queue flooding - (d2c8fa5) - 0xdev
- (**engine**) minify CSS through a real parser, not a text stripper - (bb14546) - 0xdev
- (**engine**) keep the archcard rule out of its own comment - (29113d7) - 0xdev
- (**engine**) stop masonry flattening space cards to display:block - (273ee8c) - 0xdev
- (**engine**) honor absolute media URLs and alias legacy card style - (e1d8daa) - 0xdev
- (**engine**) guard home preview endpoints and cache content graph - (6589f59) - 0xdev
- (**engine**) validate space section colors against CSS injection - (e68fc83) - 0xdev
- (**engine**) enforce auth-policy coverage for merged sub-routers - (cf88a12) - 0xdev
- (**engine**) broadsheet layout renders an actual newspaper front page - (55f9709) - 0xdev
- (**engine**) catalog preview tiles are briefly browser-cacheable - (a2a59e3) - 0xdev
- (**engine**) validate section bg_color as hex or named color - (26e30d5) - 0xdev
- (**engine**) cache templates and cap sections on the home render endpoint - (bec7fee) - 0xdev
- (**engine**) home grid renders any catalog card style, not a legacy list - (183ab27) - 0xdev
- (**preview**) extract store_preview_html helper; apply eviction to render_home_endpoint - (2885819) - 0xdev
- (**theme**) normalize all card styles in list/masonry/broadsheet layouts - (1d7cc0d) - 0xdev
- (**web**) give hand-rolled admin inputs the input-base tokens - (ecf385d) - 0xdev
- (**web**) scan .ts nav registries so their icon classes ship - (c7fbc03) - 0xdev
- (**web**) drop dead renderers, add number entry, fix i18n placeholder - (d8a6282) - 0xdev
- (**web**) sequence-guard the preview iframe and revoke blobs - (cb45a3a) - 0xdev
- (**web**) theme editor's palette seed uses ColorSeedInput - (1ee88a2) - 0xdev
- (**web**) seeded schema defaults don't count as set for group disclosure - (f099dad) - 0xdev
- (**web**) picker stage frames preload once; picking swaps instantly - (f2c7f70) - 0xdev
- (**web**) login honors dark mode and never paints pitch black - (4758eea) - 0xdev
- (**web**) gradient-stop hover ring uses the admin accent token - (5dec297) - 0xdev
- correct backdrop and background-effect editing - (bef361f) - 0xdev
- hero mascot actually renders, anchors, and flips - (7bfebf0) - 0xdev
#### Performance Improvements
- (**web**) precompile locale messages with unplugin-vue-i18n - (ac4505c) - 0xdev
#### Documentation
- (**engine**) confinement is Linux-only by design, not a pending Windows TODO - (3388602) - 0xdev
- (**engine**) mark CARD_STYLES as not a render gate - (e4c4c21) - 0xdev
#### Tests
- (**engine**) pin the RBAC model - top-level router gate + capability matrix - (194acf5) - 0xdev
- (**engine**) scope the minify idempotence property to clean input - (45b4583) - 0xdev
#### Refactoring
- (**engine**) rename the "custom" card style to "goo" - (24f383d) - 0xdev
- (**engine**) extract render_home_inner shared by render_home and the preview - (a1d571d) - 0xdev
- (**web**) tokenize raw accent hexes + enforce the accent lint rule - (a9bb5d7) - 0xdev
- (**web**) localize the media-encoder queue page - (68c7c74) - 0xdev
#### Miscellaneous Chores
- (**deps**) modernize to latest major versions and consolidate - (d95aa5c) - 0xdev
- (**engine**) clear unused-code warnings - (0476159) - 0xdev
- (**security**) document unfixable transitive advisories - (17e6170) - 0xdev
- (**version**) 1.0.0-rc.13 - (f9caaae) - 0xdev
- adopt shared just library - (9c7a11c) - 0xdev
#### Style
- repair the theme-css stylelint gate - (afc80e4) - 0xdev

- - -

## 1.0.0-rc.12 - 2026-06-21
#### Features
- (**api**) /api/v1/convert worker contract with scoped-token auth - (88de90c) - 0xdev
- (**api**) convert-scoped tokens cannot authenticate user routes - (66bc576) - 0xdev
- (**baitai**) relay the hub admin SSE into Sakka's event channel - (2f67947) - 0xdev
- (**baitai**) proxy the admin queue to the hub (list/retry/cancel) - (719a766) - 0xdev
- (**baitai**) hub admin queue carries params, error_log, encoder_online - (c253b81) - 0xdev
- (**baitai**) align hub worker routes so one worker serves both modes - (101b6a4) - 0xdev
- (**baitai**) submit cutover to the hub (opt-in, absolute caps) - (02ee2e4) - 0xdev
- (**baitai**) Sakka->hub submit client (verified against the live hub) - (c91de3a) - 0xdev
- (**baitai**) route every enqueue site through the submit cap authority - (07f17a3) - 0xdev
- (**baitai**) cap authority on the submit side; next_job relays refs - (866acc0) - 0xdev
- (**baitai**) persist submit-time capability refs on baitai_jobs - (ef5785d) - 0xdev
- (**baitai**) byte plane via capability URLs (claim-time minted, worker uses outputs) - (01f9991) - 0xdev
- (**baitai**) unauthenticated capability media endpoints (GET/PUT /media-cap) - (afa9535) - 0xdev
- (**baitai**) media_cap HMAC capability token (read/write, path-scoped, expiring) - (78def43) - 0xdev
- (**baitai**) CLI to mint baitai submit/worker API keys - (8b05d59) - 0xdev
- (**baitai**) authenticated control-plane submit + status API - (4b5e446) - 0xdev
- (**baitai**) control-plane submit/status DTOs in baitai-types - (3c1ca5c) - 0xdev
- (**baitai**) baitai's own API-key store (submit/worker roles) - (e08cf2f) - 0xdev
- (**baitai**) serve AV1/normalized variants for space-card cover videos - (49d3d1f) - 0xdev
- (**baitai**) push live admin-queue updates over SSE - (6507785) - 0xdev
- (**baitai**) serve AV1/normalized MP4 variants for content videos - (e961a17) - 0xdev
- (**baitai**) multi-output jobs + dual MP4/AV1 production - (e4ef60d) - 0xdev
- (**baitai**) cancel a pending/processing job (soft cancel) - (a01a78c) - 0xdev
- (**baitai**) ffprobe source specs on video upload + show in the queue - (f21e8df) - 0xdev
- (**baitai**) video transcoding settings UI + codec-aware CRF clamp - (be5fb26) - 0xdev
- (**baitai**) admin Blender render-submit endpoint - (900f68e) - 0xdev
- (**baitai**) wire Blender through worker + worker-plane handler - (ea86b2a) - 0xdev
- (**baitai**) claim_next filters by worker-advertised kinds - (4ee9a6a) - 0xdev
- (**baitai**) blender render tool (wraps blender -b) - (b5bcb8d) - 0xdev
- (**baitai**) Blender job kind + BlenderParams in the contract - (95f7d4f) - 0xdev
- (**baitai**) admin DTO exposes params, output path, per-attempt error_log - (5c9c386) - 0xdev
- (**baitai**) capture encoder stderr + exit + stage on failure - (a8acd4f) - 0xdev
- (**baitai**) per-attempt error_log on jobs (mark_failed_detailed) - (681f743) - 0xdev
- (**baitai**) instance-admin queue endpoint (list jobs + encoder-online + retry) - (8b28632) - 0xdev
- (**baitai**) DB retry + encoder-online probe for the admin queue - (50979aa) - 0xdev
- (**baitai**) transcode + store video variants end-to-end (worker + contract) - (cf95566) - 0xdev
- (**baitai**) carry VideoParams in the job contract - (db63c45) - 0xdev
- (**baitai**) add params_json to baitai_jobs for video settings snapshot - (3856725) - 0xdev
- (**baitai-hub**) worker + admin planes, binary + key CLI - (e28b45e) - 0xdev
- (**baitai-hub**) control plane + key-auth foundation - (93576e9) - 0xdev
- (**baitai-hub**) the hub's job queue (enqueue/claim/report/admin ops) - (364529d) - 0xdev
- (**baitai-hub**) new standalone hub crate — db foundation + key store - (0bcba98) - 0xdev
- (**content**) themes ship component-chrome defaults in the manifest - (bc0396f) - 0xdev
- (**content**) themes ship layout posture defaults in the manifest - (29282f6) - 0xdev
- (**convert**) worker poll loop + image encode + HTTP client - (de367d5) - 0xdev
- (**convert**) sakka-convert worker CLI skeleton - (8f66da9) - 0xdev
- (**convert**) add sakka-convert-types control-plane contract crate - (522df66) - 0xdev
- (**db**) add api_tokens.scope; gate non-user scopes to admins - (e0df3ae) - 0xdev
- (**db**) convert_jobs queue ops — atomic claim, lease, retry - (f770b76) - 0xdev
- (**db**) add convert_jobs queue table (sqlite + pg) - (cde785c) - 0xdev
- (**db**) per-space card_label + accent_color columns - (7ffc42b) - 0xdev
- (**db**) portal data moves to instance settings - (75b90ae) - 0xdev
- (**db**) layout overrides become explicit (presence = overridden) - (65e4eea) - 0xdev
- (**engine**) enforce ROUTE_POLICIES in middleware (double-gated) - (b27489c) - 0xdev
- (**engine**) promote route-auth policy table to a runtime module - (c952892) - 0xdev
- (**engine**) hero-preview fragment endpoint (real partial, sample items) - (b650cb4) - 0xdev
- (**engine**) confine tinymist to the per-space root (spawn seam + rewrite + URI clamp) - (c3f0e3a) - 0xdev
- (**engine**) pure helpers to confine LSP doc URIs and force initialize root - (0dd7b41) - 0xdev
- (**engine**) redeem LSP ticket into a per-space scope and resolve its root - (d579101) - 0xdev
- (**engine**) bind LSP ticket to a space, gate on per-space write role - (4c333b5) - 0xdev
- (**engine**) home hero section type + validation (catalog hero on the home) - (7f49745) - 0xdev
- (**engine**) render the catalog hero on the home; retire the splash partial - (4852183) - 0xdev
- (**engine**) visibility-safe home_hero_feed (spaces + cross-blog recent) - (2e0b0fb) - 0xdev
- (**engine**) FeaturedItem projection for posts and spaces - (8aaba37) - 0xdev
- (**engine**) hero section-type def + select field control - (a2e18e9) - 0xdev
- (**engine**) hero catalog API endpoints - (da77ef6) - 0xdev
- (**engine**) hero style + decorator preview renderers - (dad6498) - 0xdev
- (**engine**) resolve hero sections into view models - (e7d1b9b) - 0xdev
- (**engine**) hero + decorator catalog resolution - (07c4bc9) - 0xdev
- (**engine**) validate hero section enum props - (5ec0284) - 0xdev
- (**engine**) register hero section type + post demand - (75d91af) - 0xdev
- (**engine**) add HeroSpec/HeroDecoratorSpec manifest catalogs - (109bb15) - 0xdev
- (**engine**) collapse post sections into a posts type + section_style - (8dbf7fc) - 0xdev
- (**engine**) render post-sections through the section-style catalog - (0155467) - 0xdev
- (**engine**) section-style catalog GET + tile-preview routes - (f5ba01c) - 0xdev
- (**engine**) GET/PUT/DELETE /api/themes/{name}/sections/{key} + POST section-preview - (e6f436f) - 0xdev
- (**engine**) section preview render fns + generalize wrap_preview_page - (9492408) - 0xdev
- (**engine**) post-section style model + generic partial + editorial built-in - (55c83b0) - 0xdev
- (**engine**) ad-hoc card preview endpoint for live editing - (ba4df0d) - 0xdev
- (**engine**) PUT/DELETE card-style write surface - (d6d925e) - 0xdev
- (**engine**) GET a card style's structure + CSS for the editor - (92f3e9a) - 0xdev
- (**engine**) CardSpec->TOML block serializer + card CSS reader - (bae3ce0) - 0xdev
- (**engine**) marker-block surgery for CMS-managed card styles - (5358ce8) - 0xdev
- (**engine**) home-spaces preview fragment from the real partial - (811f2fe) - 0xdev
- (**engine**) make the home grid + directories catalog-driven - (b15f931) - 0xdev
- (**engine**) live card-style preview endpoint for the picker - (6e61bde) - 0xdev
- (**engine**) catalog-styles API for the card-style picker - (c218be3) - 0xdev
- (**engine**) complete the goo — a custom card_style with the gooey title - (446beb0) - 0xdev
- (**engine**) cover-less spaces render a live theme-nameplate (og PNG opt-in) - (c295404) - 0xdev
- (**engine**) card body slot tags its face + a card_label slot source - (62383dc) - 0xdev
- (**engine**) named CardSpec catalog ([cards.*]) threaded into the home context - (5c271f9) - 0xdev
- (**engine**) card.html renders a body slot from the face + slot effects - (a50f210) - 0xdev
- (**engine**) extend CardSpec — body region, visual source, slot effects - (ffed2bd) - 0xdev
- (**engine**) render the space grid in one uniform card_style - (ed1ed10) - 0xdev
- (**engine**) CARD_STYLES catalog + resolve_presentation (the card face) - (ace249a) - 0xdev
- (**engine**) curated card animation catalog (drift/aurora/shimmer/mesh) - (b5bea42) - 0xdev
- (**engine**) resolve card_visual onto the space card view-model - (0597f46) - 0xdev
- (**engine**) card_source fields + resolve_card_visual - (0fb9b8d) - 0xdev
- (**engine**) card_source + card_animation columns on spaces - (dc51c12) - 0xdev
- (**engine**) feature cover-display mode - (e17c8a5) - 0xdev
- (**engine**) per-space og:card identity image at build time - (40913ac) - 0xdev
- (**engine**) post_editorial section type + catalog entry - (5e77d81) - 0xdev
- (**engine**) expose card_label + accent_color on SpaceView - (ce0821e) - 0xdev
- (**engine**) frame axis + chapter cover_display preset expansion - (1b8ef97) - 0xdev
- (**engine**) accept + validate per-space card_label and accent_color - (1632564) - 0xdev
- (**engine**) thread card_label + accent_color into SpaceConfig - (516227b) - 0xdev
- (**media**) enqueue video transcode jobs on upload + video.* settings - (3fb4ed7) - 0xdev
- (**media**) ffmpeg video transcode (normalize/optimize/AV1/cap) + variant paths - (19baa69) - 0xdev
- (**media**) keep WebP inline, enqueue AVIF/JXL to the convert queue - (f35c81f) - 0xdev
- (**theme**) rune decorator + focus/carousel hero styles - (97c4026) - 0xdev
- (**theme**) generic hero partial + space_index branch + subnav - (24615a4) - 0xdev
- (**theme**) wrap built-in card styles in editor markers - (4515cf2) - 0xdev
- (**theme**) curated card animation effects (drift/aurora/shimmer/mesh) - (55add88) - 0xdev
- (**theme**) feature card renders by visual kind (cover/video/og) - (8b7ac94) - 0xdev
- (**theme**) feature card styles - (379739a) - 0xdev
- (**theme**) feature card branch + per-space og:image meta - (a5a2e97) - 0xdev
- (**theme**) editorial post-section styles - (1b63fe9) - 0xdev
- (**theme**) editorial post-section partial + dispatch - (5ddf17f) - 0xdev
- (**theme**) chapter card styles (panel, plaque, kicker, accent hover) - (95894a5) - 0xdev
- (**theme**) chapter/panel branch in the spaces grid - (9b017df) - 0xdev
- (**themes**) port editorial/terminal/codex section skins to the generic contract - (a6ee922) - 0xdev
- (**web**) portal hero preview via real-partial fragment; drop renderHeroPreview mirror - (be26fe8) - 0xdev
- (**web**) usePreviewFrame — shared preview doc-shell + iframe flow - (6441ff7) - 0xdev
- (**web**) compile-check i18n message keys - (0a982af) - 0xdev
- (**web**) scope-aware SectionsEditor (shared section list + preview) - (6529c4c) - 0xdev
- (**web**) FieldRenderer (one field-type to control mapping) - (aaa0ea6) - 0xdev
- (**web**) shared renderHeroPreview (one hero client-preview render) - (18518dc) - 0xdev
- (**web**) scope editor LSP to the post's space and enable it for per-space writers - (354776d) - 0xdev
- (**web**) first-class home hero editor (galleries, source dropdown, catalog preview) - (7090a5a) - 0xdev
- (**web**) home hero source labels; accept spaces source on the space hero - (d5bc3e5) - 0xdev
- (**web**) hero authoring row + preview in PortalSurface - (80245db) - 0xdev
- (**web**) hero style + decorator galleries - (eac10e0) - 0xdev
- (**web**) generic per-kind param chips + Blender in the queue - (fa31831) - 0xdev
- (**web**) cache-bust the portal preview's theme assets - (af206be) - 0xdev
- (**web**) section_style picker in the space portal editor - (e35aa3c) - 0xdev
- (**web**) live client-side updates + preview for the baitai queue - (cd2b531) - 0xdev
- (**web**) baitai admin queue page (table + dockable detail + retry) - (aa221a5) - 0xdev
- (**web**) section-style editor page + style library - (6ce7d4c) - 0xdev
- (**web**) parameterize the card editing pieces to serve section authoring - (05f392d) - 0xdev
- (**web**) live preview in the card editor - (2cb7e04) - 0xdev
- (**web**) wire the card editor's four panels + constrain the preview - (e933444) - 0xdev
- (**web**) card Effects — pick-and-see gallery applied per zone - (09f28cf) - 0xdev
- (**web**) card Style editor on CodeMirror - (581f308) - 0xdev
- (**web**) card Size panel — aspect-ratio + density presets - (00ee647) - 0xdev
- (**web**) card Structure as a visual zone stack - (f56d238) - 0xdev
- (**web**) plain-language card vocabulary + SegmentedControl - (1cb92ed) - 0xdev
- (**web**) card style library in Components → Cards (tiles + new/duplicate) - (a272e20) - 0xdev
- (**web**) card editor page (structure + CSS + preview + save) - (37f1285) - 0xdev
- (**web**) raw CSS editor surface for a card style - (e5dd1ec) - 0xdev
- (**web**) card structure editor (allowlisted slots form) - (5ba947e) - 0xdev
- (**web**) card-style API client (get/put/delete + allowlist constants) - (c8d0597) - 0xdev
- (**web**) seed theme-editor home preview from the real partial - (85e9ab3) - 0xdev
- (**web**) catalog-sourced card-style gallery picker - (c5cd2d1) - 0xdev
- (**web**) flag that the Portal live preview approximates space cards - (d1af7a8) - 0xdev
- (**web**) card animation picker (pick-by-seeing gallery) - (b14f91b) - 0xdev
- (**web**) card Source control in Presentation (auto/og/video) - (a4ad775) - 0xdev
- (**web**) expose card_source/card_animation on the space API + settings round-trip - (25f7233) - 0xdev
- (**web**) Feature card option in Presentation - (f545e83) - 0xdev
- (**web**) Chapter card option + kicker/accent/frame controls - (5d00e80) - 0xdev
- (**web**) space Portal — scope-aware landing-page editor - (71055bc) - 0xdev
- (**web**) theme workspace surfaces chrome overrides with reset - (b71af75) - 0xdev
- (**web**) component editor shows value sources with per-key reset - (a55cd84) - 0xdev
- (**web**) portal editor edits instance data, previews per theme - (dfd8c42) - 0xdev
- (**web**) Layout page shows value sources with per-field reset - (c8d6f5b) - 0xdev
- (**web**) make Components and Portal reachable again - (92d94aa) - 0xdev
- card_style prop on the homepage spaces section + editor control - (2be4dd7) - 0xdev
- validate space sections, open them to space admins, expose in contract - (ca5837b) - 0xdev
- components API exposes sources and per-key reset - (8ba08b6) - 0xdev
- component chrome resolves theme manifest defaults - (6d63a0a) - 0xdev
- layout API exposes sources and per-field reset - (f614668) - 0xdev
- builder emits per-theme resolved layout CSS - (0961ef3) - 0xdev
- layout cascade resolution (instance -> theme -> builtin) - (0b32d9e) - 0xdev
- card style inherits from the theme - (07f25a9) - 0xdev
- composable per-space card presentation - (58926f1) - 0xdev
#### Bug Fixes
- (**baitai**) gate control-plane submit to existing, in-bounds media - (893d33f) - 0xdev
- (**baitai**) bound hub I/O and the SSE relay against a hostile/slow hub - (12ba885) - 0xdev
- (**baitai**) per-API-key rate limit on the worker plane (security) - (8307343) - 0xdev
- (**baitai**) per-user in-flight job quota to bound queue flooding (security) - (baba0a5) - 0xdev
- (**baitai**) hard timeout on encode/render subprocesses (security) - (92be036) - 0xdev
- (**baitai**) validate engine + media_filename at the boundary (security) - (54d7afd) - 0xdev
- (**baitai**) image encoders report tool-missing vs not-smaller (avif skips when not beneficial) - (c0a2b29) - 0xdev
- (**baitai**) skip non-beneficial jxl variants instead of failing the job - (71fb57f) - 0xdev
- (**baitai**) preserve probe_json on move/migrate, fix canceled badge + av1 crf slider - (1ca967a) - 0xdev
- (**baitai-hub**) harden claim race, quota submits, stop error leakage - (1118130) - 0xdev
- (**changelog**) collapse duplicate sections from legacy bumps - (da2d11e) - 0xdev
- (**deps**) bump git2 0.20.4 -> 0.21.0 for RUSTSEC-2026-0183/0184 - (a27c945) - 0xdev
- (**engine**) map file:/// URIs to absolute paths on Unix - (5c7e1fe) - 0xdev
- (**engine**) route binary LSP frames through the same per-space enforcement - (c64e8a4) - 0xdev
- (**engine**) preview tiles use the theme --bg so dark themes render accurately - (d33e9a1) - 0xdev
- (**engine**) resolve the section/card catalog across the theme inheritance chain - (40e1bf8) - 0xdev
- (**engine**) write card-style files atomically - (03250d0) - 0xdev
- (**engine**) card preview inlines theme CSS instead of linking /static - (927ee0d) - 0xdev
- (**engine**) reject marker injection in card CSS + failure-safe write order - (b3a5e76) - 0xdev
- (**engine**) enforce card_source/card_animation against their catalogs - (38c9d29) - 0xdev
- (**engine**) serve preview tokens for their full TTL, not single-use - (e1e6859) - 0xdev
- (**media**) cap encoder output reads to bound runaway memory - (ac490cf) - 0xdev
- (**media**) bound image decode (pixel-bomb guard) + disable blender autoexec - (8d803a1) - 0xdev
- (**test**) update space-portal spec for the posts/masthead/hero catalog - (c161a2f) - 0xdev
- (**test**) correct hero e2e (real add-chip, post-save rebuild, populated draft check) - (0e18fff) - 0xdev
- (**theme**) scope hero carousel CSS + fix dark-theme rendering - (72833e5) - 0xdev
- (**theme**) dark-theme-safe tokens for hero badge + nav pill - (422ac42) - 0xdev
- (**theme**) pause carousel autoplay under reduced-motion; marquee tap fallback - (f4943f3) - 0xdev
- (**theme**) use a stable dark token for hero panels (dark-theme safe) - (7223107) - 0xdev
- (**theme**) drop unused ::after on animation cards; clarify fs.allow comment - (47a2d4b) - 0xdev
- (**theme**) editorial card stays editorial on hover - (67cec27) - 0xdev
- (**themes**) editorial lead uses column-gap so the feature span stays compact - (9e81c09) - 0xdev
- (**web**) portal hero preview shows skeleton on failed fetch + self-heals - (723afd0) - 0xdev
- (**web**) preview render resolves after the iframe swap - (95e5501) - 0xdev
- (**web**) escape title/bodyClass in preview doc-shell - (f98ea34) - 0xdev
- (**web**) restore space preset thumbnails; stabilize preview cache-bust - (fe6641a) - 0xdev
- (**web**) SectionsEditor re-homes layoutFields visibility + coercion tests - (160cc9a) - 0xdev
- (**web**) FieldRenderer uses ToggleSwitch for booleans (home parity) - (8426d31) - 0xdev
- (**web**) renderHeroPreview renders the hero top-bar when set - (c899073) - 0xdev
- (**web**) resolve per-space LSP permission before editor init (close enable race) - (f3ec6f3) - 0xdev
- (**web**) home hero preview solid sidebar + marquee band; enforce render test - (9894703) - 0xdev
- (**web**) point dev proxies at 127.0.0.1, not localhost - (972ad5e) - 0xdev
- (**web**) correct baitai video poster URL + scoped media paths - (a9528b5) - 0xdev
- (**web**) splitCardCss strips only the managed block it reads - (6b4f1ec) - 0xdev
- (**web**) make the card structure editor keyboard-operable - (8ca3843) - 0xdev
- (**web**) card editor data integrity on save + cross-card navigation - (e474dbf) - 0xdev
- (**web**) card editor switches to edit mode in place after first save - (b5ab117) - 0xdev
- (**web**) keep deco style-injection in lockstep with the rendered layers - (abef757) - 0xdev
- (**web**) card preview frame auto-sizes to content (no scroll overflow) - (cd3cc19) - 0xdev
- (**web**) card default-style picker is catalog-driven (drop stale enum) - (bcd7ab1) - 0xdev
- (**web**) theme-editor home preview uses the universal card contract - (cbffdd7) - 0xdev
- (**web**) component editor back target + e2e ported to the cascade contract - (4a57b33) - 0xdev
- (**web**) cap the Reading Width slider at Content Max Width - (dd10a66) - 0xdev
- (**web**) use relative asset URLs in the portal preview document - (3089455) - 0xdev
- (**web**) portal preview goes through the nonce-injecting endpoint - (6383c49) - 0xdev
- (**web**) drop the house/room metaphor from shell copy - (e922abb) - 0xdev
- harden the card-style preview surface - (a5d8ffe) - 0xdev
- server-side Portal preview rendered a non-existent template - (6de9d90) - 0xdev
- portal edits land in the store the build reads - (712551e) - 0xdev
- repair the Layout settings - (a6614ce) - 0xdev
- restore the registration settings surface - (2a6d85f) - 0xdev
#### Performance Improvements
- (**engine**) compute home post/space lists once per render - (3c83e68) - 0xdev
- (**engine**) cache the parsed template engine for live preview - (e6904a8) - 0xdev
#### Documentation
- (**baitai**) hub operator guide + clarify worker cutover flags - (39eaeeb) - 0xdev
- (**baitai**) README + JobKind doc reflect shipped video support - (9647312) - 0xdev
- (**convert**) document wire DTOs, JXL quality placeholder, and cjxl requirement - (171af8e) - 0xdev
- (**convert**) operator guide + verification notes - (84c1e08) - 0xdev
- (**engine**) correct auth-level + card-preview-test comments for middleware gating - (eb041ae) - 0xdev
- (**engine**) correct hero-preview Auth-gate rationale - (74d22b5) - 0xdev
- (**engine**) fix lsp_tickets field comment (value is LspTicket, not Instant) - (d1a93a5) - 0xdev
- (**engine**) document hero enum validation + flag home/space hero name collision - (3e03144) - 0xdev
#### Tests
- (**engine**) re-home space-RBAC unit tests onto the HTTP level - (5b3ff46) - 0xdev
- (**engine**) retarget admin RBAC regression guards at the policy table - (7583952) - 0xdev
- (**engine**) key route-coverage tests on (method, path) - (da6f9bb) - 0xdev
- (**engine**) trim unused policy imports in auth_enforcement - (f00393d) - 0xdev
- (**engine**) mark POST /auth/lsp-ticket HandlerGated (per-space write gate) - (ed42f2f) - 0xdev
- (**engine**) HTTP-level witness for GET /media private-file filter - (088f3aa) - 0xdev
- (**engine**) mark dynamic gates HandlerGated + lock behavioral coverage - (6dcf3d5) - 0xdev
- (**engine**) keep git content-read routes Auth (multi-gate, not SpaceRead) - (2caab61) - 0xdev
- (**engine**) relabel global-admin + per-space routes to true levels - (48e822c) - 0xdev
- (**engine**) extend AuthLevel with space + handler-gated levels - (c67688a) - 0xdev
- (**engine**) assert LSP rootUri is well-formed (catches \\?\ leak) - (c5e0027) - 0xdev
- (**engine**) pin LSP URI-containment symlink-escape contract - (a699f3f) - 0xdev
- (**engine**) tighten LSP ticket redemption assertion; clarify scope error - (0118bfc) - 0xdev
- (**engine**) home hero limit bounds rejected (0/101) and accepted (50) - (f3b0a3c) - 0xdev
- (**engine**) restore catalog field-name allowlist incl. hero fields - (a5ee14d) - 0xdev
- (**engine**) pin the card allowlists to their TypeScript mirror - (51ac745) - 0xdev
- (**engine**) card_source validation test follows the populated catalog - (af9bb09) - 0xdev
- (**web**) assert hero section's real props reach the fragment endpoint - (e315529) - 0xdev
- (**web**) @heavy e2e for per-space scoped editor LSP - (4c72eea) - 0xdev
- (**web**) e2e home hero workflow + draft exclusion - (05fdc24) - 0xdev
- (**web**) enable card-identity @heavy e2e; drop superseded Chapter test - (ca32b8c) - 0xdev
- (**web**) align space-portal e2e with the collapsed posts model - (033e71c) - 0xdev
- (**web**) e2e hero authoring round-trip + draft exclusion - (749eefa) - 0xdev
- (**web**) drop dead web/dist copy from the e2e fixture (frontend is embedded) - (1193a6b) - 0xdev
- (**web**) align PortalSurface tests with the collapsed posts model - (9cae57c) - 0xdev
- (**web**) e2e for the baitai admin queue (render, diagnostics, retry round-trip) - (154861d) - 0xdev
- (**web**) cover grain-only and hidden-grain edges for domDecoLayers - (3e02d24) - 0xdev
- (**web**) e2e — author a Chapter-like card, see it in the catalog, persist - (5612b96) - 0xdev
- (**web**) retarget the card-identity e2e specs to the universal partial - (68d90fb) - 0xdev
- (**web**) card-identity animation source e2e - (22be279) - 0xdev
- (**web**) card-identity source axis e2e (og overrides cover) - (0891513) - 0xdev
- (**web**) card-identity floor e2e (feature card + per-space og:card) - (b0289d9) - 0xdev
- (**web**) chapter + editorial card-pattern vitest + e2e - (871051b) - 0xdev
- (**web**) space Portal e2e — full edit/save/persist loop - (eafeac9) - 0xdev
#### Build system
- move cargo profiles to workspace root + slim dev debuginfo - (2e935b1) - 0xdev
#### Refactoring
- (**baitai**) move admin contract DTOs to the shared baitai-types crate - (9696816) - 0xdev
- (**baitai**) rename convert subsystem to baitai (crates, queue, contract, routes, scope) - (379f79d) - 0xdev
- (**engine**) drop redundant in-handler admin gates in media/baitai admin - (6f767fb) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin content mgmt - (087d009) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin security/users - (7ef4e63) - 0xdev
- (**engine**) drop redundant in-handler admin gates in lib/components/portal - (dcac9dc) - 0xdev
- (**engine**) drop redundant in-handler admin gates in content/settings core - (b6f7061) - 0xdev
- (**engine**) drop redundant in-handler admin gates in themes (middleware enforces) - (b949c3c) - 0xdev
- (**engine**) drop redundant in-handler space gates (middleware enforces) - (79f5ec8) - 0xdev
- (**engine**) dedup LSP rootUri via shared path_to_file_uri; reject file:// authority - (d28690c) - 0xdev
- (**engine**) render hero from FeaturedItem; resolve_hero by key - (f73711a) - 0xdev
- (**engine**) HeroMode::as_str() replaces Debug-format at 4 sites - (8fb6a82) - 0xdev
- (**engine**) retire the unused layout_*.html partials and their CSS - (c16a1ab) - 0xdev
- (**engine**) retire the bespoke section_post_*.html partials - (17e1aad) - 0xdev
- (**engine**) rename validate_card_key → validate_style_key - (42c4fe3) - 0xdev
- (**engine**) delete the render-dead cover_display / card_custom plumbing - (5db519d) - 0xdev
- (**engine**) render the directory pages through the universal CardSpec partial - (8d70765) - 0xdev
- (**engine**) render the minimal card via the universal CardSpec partial - (45b71e7) - 0xdev
- (**engine**) render the dominant card via the universal CardSpec partial - (211c5de) - 0xdev
- (**engine**) render the gallery card via the universal CardSpec partial - (1bdb866) - 0xdev
- (**engine**) render the chapter card via the universal CardSpec partial - (8de948a) - 0xdev
- (**theme**) delete the dead bespoke card CSS superseded by the partial - (c20ae0c) - 0xdev
- (**web**) localize shared UI primitive defaults and labels - (2e16057) - 0xdev
- (**web**) localize shared UI primitives - (e44325b) - 0xdev
- (**web**) localize editor blocks and shared modals/galleries - (3b4006f) - 0xdev
- (**web**) localize the admin pages - (46ab86f) - 0xdev
- (**web**) SectionsEditor renders through usePreviewFrame - (756b54d) - 0xdev
- (**web**) localize the kanri admin shell - (0f8d756) - 0xdev
- (**web**) localize settings, theme, and component-editor panels - (d83de2f) - 0xdev
- (**web**) FixturePreview renders through usePreviewFrame - (aeccf70) - 0xdev
- (**web**) localize content, library, and card-editor components - (b929da6) - 0xdev
- (**web**) localize the content filter bar - (1803871) - 0xdev
- (**web**) HomeSectionsPage delegates sections to SectionsEditor - (e4bfa7a) - 0xdev
- (**web**) PortalSurface delegates to SectionsEditor - (b1837c7) - 0xdev
- (**web**) extract useStyleEditor from the card + section editors - (6820b16) - 0xdev
- (**web**) effects panel reuses SegmentedControl + stable target - (e4372d9) - 0xdev
- (**web**) card editor on UiEditor panel rail (Structure/Style/Effects) - (4af97c7) - 0xdev
- (**web**) card structure editor uses OptionSelect + icon buttons - (dbd286b) - 0xdev
- (**web**) drop Components from the global nav rail - (872adb1) - 0xdev
- (**web**) Presentation keeps card identity; Portal owns page layout - (1a38096) - 0xdev
- dissolve render-dead per-space card-style columns - (eef62d6) - 0xdev
#### Miscellaneous Chores
- (**deps**) swap cookie-chain exemptions for trusted audits - (89735f9) - 0xdev
- (**deps**) vet-exempt the ureq-3 cookie chain - (78e5c71) - 0xdev
- (**supply-chain**) certify wait-timeout 0.2.1 safe-to-deploy - (9f1ea47) - 0xdev
- (**version**) 1.0.0-rc.12 - (98d11e4) - 0xdev
- (**web**) bump vite to 7.3.5 + force js-yaml >=4.2.0 (security) - (b27912c) - 0xdev
- clear feature-card-removal leftovers - (639ebbf) - 0xdev
- drop the stale tracked engine/themes/default artifact - (2d4804f) - 0xdev
#### Style
- (**web**) card-style tiles use admin tokens (dark mode) - (a9ada58) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.11 - (369e61c) - 0xdev
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## 1.0.0-rc.14 - 2026-10-17
#### Features
- (**engine**) add bench recipe for criterion benchmarks - (d48c0ff) - 0xdev
- (**engine**) budget reputation-provider calls against the published allowance - (dc5cc56) - 0xdev
- (**engine**) carry Tor/VPN blocklists across an IP-reputation checker rebuild - (629c150) - 0xdev
- (**engine**) reputation settings hot-apply to the running checker - (4b2ee46) - 0xdev
- (**engine**) IP-reputation checker is swappable at runtime - (80cae57) - 0xdev
- (**engine**) block log gains a 24h hourly ring and a last-block record - (5f26cb0) - 0xdev
- (**engine**) one home posts partial serves all three type names - (d5cf2ac) - 0xdev
- (**engine**) unified posts rendering with per-source default headings - (ce7a876) - 0xdev
- (**engine**) one posts section type with a source, legacy names aliased - (60e4b3d) - 0xdev
- (**engine**) sakka theme migrate rewrites legacy Tera syntax in user themes - (388ff60) - 0xdev
- (**engine**) instance admins set a space's delegation ceiling over HTTP - (4589ec4) - 0xdev
- (**engine**) admin bar style setting is the reader bar's instance default - (69093c1) - 0xdev
- (**engine**) write-only instance secrets endpoints - (32eab1b) - 0xdev
- (**engine**) space-scoped settings endpoint - (5c7a128) - 0xdev
- (**engine**) instance + user scoped settings endpoints - (9b37ad6) - 0xdev
- (**engine**) scoped settings apply engine with restart metadata - (1aad275) - 0xdev
- (**engine**) scoped settings read engine - (e942f1f) - 0xdev
- (**engine**) manifest validation engine - (25cc325) - 0xdev
- (**engine**) manifest user + space inventories - (505a967) - 0xdev
- (**engine**) settings manifest types + instance inventory - (f4c0f56) - 0xdev
- (**web**) unify settings rows and inline persistence - (007d5e5) - 0xdev
- (**web**) SettingRow, one manifest-driven row with inline commit state - (455cf69) - 0xdev
- (**web**) settings.fields i18n keys with coverage test - (97eb905) - 0xdev
- (**web**) useSettingCommit with revert, undo and confirm - (a86f265) - 0xdev
- (**web**) settings manifest, scope and rebuild helpers - (1a72d34) - 0xdev
- (**web**) the firewall hero reports a layer that is on but enforcing nothing - (8bfe007) - 0xdev
- (**web**) firewall automated tab — instant-apply levels, categories, country rules - (333fca6) - 0xdev
- (**web**) firewall rules tab — unified lazy list with per-row verdict - (9d87a45) - 0xdev
- (**web**) firewall dashboard tab - cockpit telemetry + three-state layers - (0c1138f) - 0xdev
- (**web**) localize the unified Logs page - (0979722) - 0xdev
- (**web**) LogsPage merges audit/firewall/honeypot/encode into one filterable feed - (cba7b97) - 0xdev
- (**web**) LogFeed component with inline-expandable typed detail rows - (2ae4b32) - 0xdev
- (**web**) LogEntry model and source adapters for audit/firewall/honeypot/encode - (e0a54d9) - 0xdev
- (**web**) add MultiSelect, a reusable multi-value filter dropdown - (6ceca9e) - 0xdev
- (**web**) require a response contract on every request() call - (1bd72be) - 0xdev
- (**web**) useAuth accepts a drifted auth/me in production builds - (91f5706) - 0xdev
- (**web**) dev-throw/prod-log response-contract policy with noContent and unvalidated sentinels - (65930f6) - 0xdev
- (**web**) posts section edits as a stream or a shelf - (ec8c1e8) - 0xdev
- (**web**) '/' focuses the settings search box - (7e3f4be) - 0xdev
- (**web**) accessible ToggleSwitch and FormField association - (f4c955e) - 0xdev
- (**web**) editor settings as a full page on the settings shell - (29f4560) - 0xdev
- (**web**) branding settings own the site identity scalars - (e999dd7) - 0xdev
- (**web**) admin settings hub on the settings shell - (87a219f) - 0xdev
- (**web**) settings search index with manifest parity gates - (e5aa7e1) - 0xdev
- (**web**) SettingsShell and settings search components - (a679cd5) - 0xdev
- (**web**) one save footer for kanri space settings via a multi-registrant save context - (26b0c12) - 0xdev
- (**web**) write-only SecretInput driven by secrets_set, adopted for integrations - (bdecb5d) - 0xdev
- (**web**) RadioCardGroup — accessible card-style radio selection - (8d00c07) - 0xdev
- (**web**) surface restart-required settings with a warning badge and post-save notice - (82b3022) - 0xdev
- (**web**) scoped settings client with legacy adapters - (7525b4a) - 0xdev
- integrate editable sites and confined compilation - (5411555) - 0xdev
- add themed section pages with scoped customization - (d4ca8f6) - 0xdev
- add encoding recipes and stream protected outputs - (92407aa) - 0xdev
- integrate space policies and appearance editors - (a7a8206) - 0xdev
- enforce and observe crawler policies - (f7f57dd) - 0xdev
- render theme gallery from validated palette metadata - (6eb8bce) - 0xdev
- the firewall dashboard shows which provider is holding back, and why - (2b9048b) - 0xdev
- firewall status distinguishes an empty blocklist from off - (344f687) - 0xdev
- firewall status carries 24h telemetry; allow/blocklists paginate - (363de93) - 0xdev
- validate page, remix, library, bundle, and build API responses - (aa704db) - 0xdev
- validate auth, passkey, TOTP, and OIDC API responses - (3a71124) - 0xdev
- validate git, version, and remote API responses - (7005384) - 0xdev
- validate user, permission, membership, and invitation API responses - (9624ebb) - 0xdev
- validate firewall, honeypot, audit, and crawler API responses - (e041fc1) - 0xdev
- validate scoped-settings API responses - (2973ddd) - 0xdev
- validate theme catalog, component, layout, and addon API responses - (802467e) - 0xdev
- validate theme file, token, structure, and appearance API responses - (47e490e) - 0xdev
- validate media and stats API responses - (ee34b2b) - 0xdev
- validate post, category, trash, and tag API responses - (686939f) - 0xdev
- validate spaces and portal API responses against generated contracts - (11a42e7) - 0xdev
- totp status reports when two-factor was configured - (8d05794) - 0xdev
- users set their display name from the profile page - (bca750f) - 0xdev
- emit settings manifest through the api codegen chain - (b61ab90) - 0xdev
#### Bug Fixes
- (**ci**) run both schema emitters so the settings manifest drift gate is real - (7003943) - 0xdev
- (**engine**) tell a rate-limited provider apart from a broken one - (3a4a0da) - 0xdev
- (**engine**) stop capping a blocklist download at the provider timeout - (97f7fde) - 0xdev
- (**engine**) stop a reputation-provider outage from parking a thread per IP - (425ef66) - 0xdev
- (**engine**) correct the VPN-list guard's rationale, log via tracing - (8247128) - 0xdev
- (**engine**) fix the dead X4BNet VPN list URL, guard against empty fetches - (ce5ee13) - 0xdev
- (**engine**) stop the coalescing rebuild from dropping a queued caller's write - (08c5e3b) - 0xdev
- (**engine**) cap a post's version-history page - (f4bcfba) - 0xdev
- (**engine**) coalesce IP-reputation rebuilds to close a cancellation gap - (f872deb) - 0xdev
- (**engine**) bound and offload blocking IP-reputation HTTP calls - (bdfb100) - 0xdev
- (**engine**) serialize IP-reputation checker rebuilds - (56ff870) - 0xdev
- (**engine**) saturate requeued block-occurrence counts, document record_block_at ordering assumption - (57cd4ac) - 0xdev
- (**engine**) stop leaking firewall posture from public settings read - (bcc7771) - 0xdev
- (**engine**) re-queue failed block-flush writes, don't drop them - (1d4e109) - 0xdev
- (**engine**) flush block events as occurrence deltas, not re-sent snapshots - (ba45f53) - 0xdev
- (**engine**) reputation hot-apply covers secrets, import, DB errors - (b675a29) - 0xdev
- (**engine**) posts section validates its source at the write boundary - (5d1ede9) - 0xdev
- (**engine**) home sections preview no longer needs every theme site-wide - (ba6b118) - 0xdev
- (**engine**) build results report which themes were excluded, and why - (929c139) - 0xdev
- (**engine**) theme migrate rewrites only inside Tera expressions - (e7a6dc5) - 0xdev
- (**engine**) scaffold prune logs what it removes - (39ff94c) - 0xdev
- (**engine**) scaffold restore prunes files the scaffold no longer ships - (aa175f8) - 0xdev
- (**engine**) dangling theme assignments fall back to the default theme - (f90201c) - 0xdev
- (**engine**) a broken theme no longer kills the whole site build - (79b85d1) - 0xdev
- (**engine**) logo falls back to medium width when size is unset - (648dd56) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) mac_config becomes admin-readable policy instead of a write-only secret - (e5fcd51) - 0xdev
- (**engine**) clear space cover_remix_id on zero, matching the wire contract - (8b84aee) - 0xdev
- (**engine**) accept the legacy 1/0 boolean vocabulary for user preferences - (e15c690) - 0xdev
- (**engine**) accept empty default_visibility as unset in the settings manifest - (95d21c5) - 0xdev
- (**engine**) tighten settings import validation parity - (f93bf16) - 0xdev
- (**engine**) settings export v2 carries non-manifest config in a tolerant extra map - (b89158a) - 0xdev
- (**engine**) settings export v2 excludes secrets and covers TOML infra keys - (08800ae) - 0xdev
- (**engine**) trigger commit and rebuild after space settings patch - (3156c82) - 0xdev
- (**engine**) require space visibility at validation, closing a theme partial-write window - (f6f3110) - 0xdev
- (**engine**) correct manifest pref types to match wire reality - (cffd0cf) - 0xdev
- (**web**) preserve preview width edits during resize - (2aeaa64) - 0xdev
- (**web**) precompile locales without glob dependencies - (8a42a58) - 0xdev
- (**web**) unify scoped settings and save feedback - (574f0b4) - 0xdev
- (**web**) improve shared control sizing and accessibility - (1b2b4a0) - 0xdev
- (**web**) settings coverage test asserts strings, migration warns - (f227500) - 0xdev
- (**web**) useSettingCommit guards every entry point, hooks run after save - (4ea00cb) - 0xdev
- (**web**) a blocklist that failed to load reads "Not blocking", not "Not configured" - (2d0e079) - 0xdev
- (**web**) label the add-rule modal's ip and note inputs - (8d60dd8) - 0xdev
- (**web**) firewall rules cache race + missing ARIA labels - (4fe73f7) - 0xdev
- (**web**) custom threshold stepper disables while committing; relink search index to Automated tab - (cd9496b) - 0xdev
- (**web**) reconcile firewall rule flips with server truth - (60cc400) - 0xdev
- (**web**) firewall kill switch is optimistic; dashboard tests unmount - (29af450) - 0xdev
- (**web**) read timezone-less log timestamps as UTC and format honeypot first-seen - (3c7708b) - 0xdev
- (**web**) posts pickers request the full 500-post ceiling - (482fc16) - 0xdev
- (**web**) slash hotkey works on layouts where / needs Shift - (a8f5cc3) - 0xdev
- (**web**) settings review carries — race, ARIA, dead handler, escaping - (08ab620) - 0xdev
- (**web**) quick settings popover no longer closes on its own opening click - (2aa20ac) - 0xdev
- (**web**) branding save rebuilds the public site - (f1197da) - 0xdev
- (**web**) editor settings jump opens the Advanced disclosure to land - (7da851b) - 0xdev
- (**web**) unset logo position and size read as Default, not None - (a4156dc) - 0xdev
- (**web**) drop bot protection's internal title now that the hub header carries it - (3c824e8) - 0xdev
- (**web**) search index gates both directions and routes cross-page jumps - (01a3262) - 0xdev
- (**web**) settings search matches section labels and stops advertising unwired shortcuts - (56fc87a) - 0xdev
- (**web**) kanri presentation discard reverts to server state, not the stale mount prop - (85be8fb) - 0xdev
- (**web**) kanri presentation edits revert on discard like the rest of the footer - (521ac76) - 0xdev
- (**web**) drop the duplicated custom-flag count line - (7193a68) - 0xdev
- (**web**) restore tier-card fidelity — custom detail, default annotation, orange badge - (1b2a249) - 0xdev
- (**web**) render RadioCardGroup detail outside the radio button, matching the source design - (d156727) - 0xdev
- (**web**) neutral page-mode badge and secrets-only restart-reset assertion - (a4f4385) - 0xdev
- (**web**) render SectionCard subtitle, description, and actions that callers already pass - (603a9cc) - 0xdev
- (**web**) read integrations settings from their real runtime-settings keys - (3270219) - 0xdev
- (**web**) send the GeoIP database path when saving integrations - (0ed92fa) - 0xdev
- recover failed previews without weakening isolation - (a966830) - 0xdev
- preserve preview controls behind opaque iframe isolation - (c1e4c35) - 0xdev
- reclaim idle limiter buckets without blocking async workers - (fa5d4a7) - 0xdev
- bind OIDC flows to their originating browser - (0b083c5) - 0xdev
- update Ammonia for case-insensitive CSS URLs - (aeca227) - 0xdev
- keep staged binaries out of runtime image layers - (c3eeafc) - 0xdev
- accept CRLF frontmatter in content files - (4b5f663) - 0xdev
- make container builds and compiler startup portable - (6cd12e9) - 0xdev
- replace vulnerable Stylelint glob dependencies - (f8d56f7) - 0xdev
- update runtime dependencies and complete delta audits - (833512d) - 0xdev
- publish complete immutable site generations - (ec5341b) - 0xdev
- update h2 and record reviewed Rust dependency deltas - (efa748a) - 0xdev
- exclude private posts from public content graphs - (82afccc) - 0xdev
- store portal server previews outside public output - (5c4fc1b) - 0xdev
- align post timestamps and responsive table actions - (897222d) - 0xdev
- finish editor recovery and private duplication - (b2ea2ab) - 0xdev
- clarify access policies and audit identities - (1a6fa2f) - 0xdev
- negative pagination limits no longer disable the cap - (5064bba) - 0xdev
- clamp negative pagination limits instead of only capping above - (e5009bf) - 0xdev
- validate the profile PATCH response against its generated schema - (981bfc8) - 0xdev
- share the hub attempt-failure type and cover the preview render path - (a8dd955) - 0xdev
- keep the lsp resolution doc on its function and pin the auth-theme wire key - (0403924) - 0xdev
- block-event reason is a closed enum in the contract - (2ca20c9) - 0xdev
- close the component-source and finding-severity contracts, keep heroPreview string-safe - (3044d20) - 0xdev
- display names reject bidi override characters and surface server errors - (c064fc6) - 0xdev
#### Performance Improvements
- (**engine**) only offload a reputation check that can actually block - (886ae90) - 0xdev
#### Documentation
- (**engine**) correct the history-limit comment to match the clamp - (6ca0465) - 0xdev
- (**engine**) own the reputation check's fail-open decision in the comment - (9b3aa02) - 0xdev
- (**engine**) sharpen the pagination clamp's rationale and mark it must-use - (4f8010f) - 0xdev
- (**engine**) migrate test comment states the corruption cases directly - (fd3c78c) - 0xdev
#### Tests
- (**engine**) assert the Tor/VPN carry tests install a new checker - (a1e22ae) - 0xdev
- (**engine**) prove update_portal_config leaves header/footer alone when omitted - (d865c2b) - 0xdev
- (**engine**) drive the settings round-trip gate through the real handlers - (9846f6c) - 0xdev
- (**engine**) settings manifest parity gates - (ca5f2b3) - 0xdev
- (**engine**) cover Float/Int in settings validation - (2fb2a21) - 0xdev
- (**web**) await role persistence and scope added sections - (5075762) - 0xdev
- (**web**) isolate shared browser fixture state - (a87ad61) - 0xdev
- (**web**) keep the firewall page's status fixture in step with the dashboard's - (f8ee1a0) - 0xdev
- (**web**) cover removing a firewall rule through the UI - (357027f) - 0xdev
- (**web**) firewall e2e — three tabs, instant apply, verdict flip, three-state hero - (8d61935) - 0xdev
- (**web**) e2e drives the unified Logs page - (c9cd71f) - 0xdev
- (**web**) cover the logs action-failure path and drop the dead subtitle prop - (04933a8) - 0xdev
- (**web**) allowlist reason names the error-body raw-fetch sites too - (d9cb5c6) - 0xdev
- (**web**) quick-edit posts mock carries the full PostEntry contract - (8a94466) - 0xdev
- (**web**) scope the contract-guard claim and harden the canary shape - (7732fd7) - 0xdev
- (**web**) e2e page fixture fails specs on contract-validation console errors - (b86f326) - 0xdev
- (**web**) pin the direct-fetch allowlist - (721cc34) - 0xdev
- (**web**) pin the posts-body scope guard and mode-switch preservation - (17d3978) - 0xdev
- (**web**) e2e covers the posts section stream-and-shelf flow - (4644f08) - 0xdev
- (**web**) e2e raises role ceilings through the new admin endpoint - (49148eb) - 0xdev
- (**web**) settings specs assert headings, not ambiguous text matches - (c1510a9) - 0xdev
- (**web**) card specs write space settings through the scoped PATCH - (babf667) - 0xdev
- (**web**) hero section row label is 'Hero', not 'Hero Banner' - (5c9740a) - 0xdev
- (**web**) e2e specs catch up with switch roles, shell rail, and sections editor - (d0905c3) - 0xdev
- (**web**) e2e bootstrap raises the role ceiling before its space-admin grant - (d334e2d) - 0xdev
- verify publication and restore browser fixture state - (c69f6d6) - 0xdev
- invitation counts asserted page-independent under negative limits - (b8d4773) - 0xdev
#### Refactoring
- (**engine**) extract shared page-window clamp helper - (84aa1b8) - 0xdev
- <span style="background-color: #d73a49; color: white; padding: 2px 6px; border-radius: 3px; font-weight: bold; font-size: 0.85em;">BREAKING</span>(**engine**) replace monolithic settings PUT and preferences handler with scoped settings API - (8bea725) - 0xdev
- (**web**) derive the firewall types from the generated contract - (eee85fc) - 0xdev
- (**web**) drag the honeypot list out to Logs - (50788b1) - 0xdev
- (**web**) sweep the now-dead firewall status fetch after the log removal - (05acfac) - 0xdev
- (**web**) drag the firewall connection log out to Logs - (f939497) - 0xdev
- (**web**) route /admin/logs and fold the audit page into it - (76d972f) - 0xdev
- (**web**) one guard for the home posts-body handoff - (31fa1db) - 0xdev
- (**web**) settings polish — error banner, card descriptions, honest tests - (78a4a6a) - 0xdev
- (**web**) profile on the shared components with full localization - (5b3c490) - 0xdev
- (**web**) quick settings popover replaces the editor settings dialog - (e7dce4b) - 0xdev
- (**web**) bot protection joins the settings hub with redirects - (c392f25) - 0xdev
- (**web**) MFA mode rows on SegmentedControl - (80c2a39) - 0xdev
- (**web**) NumberStepper for the settings number inputs - (71498b0) - 0xdev
- (**web**) shared ToggleSwitch across content, git, and media settings - (5858f5a) - 0xdev
- (**web**) bot protection tiers on RadioCardGroup, flags on ToggleSwitch - (426d0f9) - 0xdev
- (**web**) align ConfirmModal to its callers' API and replace native confirms in settings surfaces - (f4fdf4c) - 0xdev
- extract section preview API helpers - (22d9e7c) - 0xdev
- extract preview fixtures and API unit tests - (5dbcab1) - 0xdev
- separate server administration from CLI commands - (0f0ffbd) - 0xdev
- move invitation tests into a child module - (eaf0737) - 0xdev
- split settings tests by topic - (240a5f5) - 0xdev
- extract settings manifest unit tests - (5d3ae88) - 0xdev
- extract scoped settings test modules - (e36037d) - 0xdev
- extract API routes and build client - (e76f24b) - 0xdev
- extract space API tests into a child module - (2a100f9) - 0xdev
- separate page rendering and schema tests by topic - (d8d1895) - 0xdev
- separate template regression tests - (4691a3c) - 0xdev
- extract API regression tests - (504089a) - 0xdev
- extract public post card projections - (e036ec9) - 0xdev
- group post regressions by behavior - (66d7775) - 0xdev
- separate post mutations and metadata - (815bd63) - 0xdev
- extract blog and wiki article rendering - (d5ec89b) - 0xdev
- extract shared interaction styles - (e1c6bee) - 0xdev
- separate page routes and renderer tests - (1a5e1bc) - 0xdev
- remove the unused standalone async build entrypoint - (49cc69d) - 0xdev
- extract content graph tests - (fb87fc6) - 0xdev
- extract component fixtures and regression tests - (bc68e6f) - 0xdev
- extract portal tests and shared API request helper - (12f8376) - 0xdev
- separate build and server responsibilities - (ca7719a) - 0xdev
- extract encoding admin and local storage tests - (2f6bdb2) - 0xdev
- extract post API tests into a child module - (230b5c5) - 0xdev
- separate editor controller and LSP tests - (22dd799) - 0xdev
- extract theme catalog and CSS test modules - (01842e8) - 0xdev
- extract the IP-reputation checker builder from server startup - (d829e2f) - 0xdev
- bound the honeypot admin list explicitly - (387ec4c) - 0xdev
#### Miscellaneous Chores
- (**web**) explain Option widening in code terms in comments and test names - (929df5b) - 0xdev
- format the Rust workspace - (6e1ad39) - 0xdev
- update vulnerable dependencies and release checks - (2378efa) - 0xdev
- update the vendored exclude script - (fefe143) - 0xdev
- update vendored exclude script - (6bde1ad) - 0xdev
- merge settings row and commit model - (9305f6e) - 0xdev
- refresh vendored just exclude - (efe253d) - 0xdev
- vendor just exclude for analyzer worktree exclusions - (1370eeb) - 0xdev
- ignore worktree copies in search and language servers - (5950840) - 0xdev
- gitignore .docs-vault.json - (7831ad1) - 0xdev

- - -

## 1.0.0-rc.13 - 2026-07-14
#### Features
- (**engine**) confine blender render (sandbox slice 2) - (6471450) - 0xdev
- (**engine**) confine render subprocesses (sandbox slice 1, clean tools) - (4cbee73) - 0xdev
- (**engine**) backdrop layer - top artwork that bleeds into the page - (cf30524) - 0xdev
- (**engine**) section field schema carries grouping + control hints - (4d30903) - 0xdev
- (**engine**) plumb home section layout to a data-layout attribute - (4f52449) - 0xdev
- (**engine**) POST /home-sections/render — 1:1 home preview token - (e45fb69) - 0xdev
- (**engine**) render_home_preview — full home from unsaved sections+chrome, forced mode - (fddf2fb) - 0xdev
- (**theme**) post-card layout arrangements for home sections - (fbf12cf) - 0xdev
- (**theme**) space-card layout arrangements + list/masonry normalization - (7da3241) - 0xdev
- (**web**) adopt eslint (essential tier) and fix its findings - (3980b69) - 0xdev
- (**web**) Backdrop section in the theme editor's Background panel - (b6e99ee) - 0xdev
- (**web**) sections editor renders schema field groups - (b790bc8) - 0xdev
- (**web**) card-style picker becomes a trigger + full-screen modal - (b92796e) - 0xdev
- (**web**) EditorDialog gains a full-screen size - (7f0daf6) - 0xdev
- (**web**) number fields use an admin-styled stepper, not the native spinner - (be3a84b) - 0xdev
- (**web**) theme-token lint catches white keyword + raw accent hexes - (e22141f) - 0xdev
- (**web**) card-style picker shows whole card scaled to fit - (739ec81) - 0xdev
- (**web**) home portal preview renders 1:1 via /home-sections/render - (14a2dc0) - 0xdev
- (**web**) renderHomePreview client + usePreviewFrame.renderToken - (227d32b) - 0xdev
- (**web**) FixturePreview in-preview toggle + theme-editor mode control - (f3d0912) - 0xdev
- (**web**) picker preview galleries follow admin dark mode - (ffc96b9) - 0xdev
- (**web**) catch raw grays in scoped <style>, sweep chrome to tokens - (7155193) - 0xdev
- (**web**) dark-mode portal editor chrome + reactive live preview - (1febbda) - 0xdev
#### Bug Fixes
- (**engine**) sign private media URLs on the S3 backend - (b1b5575) - 0xdev
- (**engine**) extend the IP firewall and rate limit to the public surface - (c2c18c9) - 0xdev
- (**engine**) resolve the real client IP across all firewall consumers - (f66c462) - 0xdev
- (**engine**) derive stored media Content-Type from the validated extension - (2b306fc) - 0xdev
- (**engine**) floor admin-WAN MFA to Required even when policy says Exempt - (9fc8f63) - 0xdev
- (**engine**) enforce the admin-WAN MFA floor on OIDC login - (287ad48) - 0xdev
- (**engine**) revoke DB sessions on password change and admin reset - (51430a2) - 0xdev
- (**engine**) roll back a media upload when its row insert fails - (e4bfcf0) - 0xdev
- (**engine**) gate private .webp/.avif originals in the media serve path - (b12af9d) - 0xdev
- (**engine**) validate category color at the write boundary - (c510f96) - 0xdev
- (**engine**) default-deny the tinymist LSP proxy to an editor allow-list - (ea40096) - 0xdev
- (**engine**) close user-CSS addon sandbox bypasses - (9b8461b) - 0xdev
- (**engine**) close RBAC gaps from the Phase 2 audit - (8797716) - 0xdev
- (**engine**) harden admin bootstrap, invitation redemption, and setup - (3d38299) - 0xdev
- (**engine**) cap the regenerable variant cache to bound disk growth - (d368cac) - 0xdev
- (**engine**) harden baitai job-submit against backend spoofing and queue flooding - (d2c8fa5) - 0xdev
- (**engine**) minify CSS through a real parser, not a text stripper - (bb14546) - 0xdev
- (**engine**) keep the archcard rule out of its own comment - (29113d7) - 0xdev
- (**engine**) stop masonry flattening space cards to display:block - (273ee8c) - 0xdev
- (**engine**) honor absolute media URLs and alias legacy card style - (e1d8daa) - 0xdev
- (**engine**) guard home preview endpoints and cache content graph - (6589f59) - 0xdev
- (**engine**) validate space section colors against CSS injection - (e68fc83) - 0xdev
- (**engine**) enforce auth-policy coverage for merged sub-routers - (cf88a12) - 0xdev
- (**engine**) broadsheet layout renders an actual newspaper front page - (55f9709) - 0xdev
- (**engine**) catalog preview tiles are briefly browser-cacheable - (a2a59e3) - 0xdev
- (**engine**) validate section bg_color as hex or named color - (26e30d5) - 0xdev
- (**engine**) cache templates and cap sections on the home render endpoint - (bec7fee) - 0xdev
- (**engine**) home grid renders any catalog card style, not a legacy list - (183ab27) - 0xdev
- (**preview**) extract store_preview_html helper; apply eviction to render_home_endpoint - (2885819) - 0xdev
- (**theme**) normalize all card styles in list/masonry/broadsheet layouts - (1d7cc0d) - 0xdev
- (**web**) give hand-rolled admin inputs the input-base tokens - (ecf385d) - 0xdev
- (**web**) scan .ts nav registries so their icon classes ship - (c7fbc03) - 0xdev
- (**web**) drop dead renderers, add number entry, fix i18n placeholder - (d8a6282) - 0xdev
- (**web**) sequence-guard the preview iframe and revoke blobs - (cb45a3a) - 0xdev
- (**web**) theme editor's palette seed uses ColorSeedInput - (1ee88a2) - 0xdev
- (**web**) seeded schema defaults don't count as set for group disclosure - (f099dad) - 0xdev
- (**web**) picker stage frames preload once; picking swaps instantly - (f2c7f70) - 0xdev
- (**web**) login honors dark mode and never paints pitch black - (4758eea) - 0xdev
- (**web**) gradient-stop hover ring uses the admin accent token - (5dec297) - 0xdev
- correct backdrop and background-effect editing - (bef361f) - 0xdev
- hero mascot actually renders, anchors, and flips - (7bfebf0) - 0xdev
#### Performance Improvements
- (**web**) precompile locale messages with unplugin-vue-i18n - (ac4505c) - 0xdev
#### Documentation
- (**engine**) confinement is Linux-only by design, not a pending Windows TODO - (3388602) - 0xdev
- (**engine**) mark CARD_STYLES as not a render gate - (e4c4c21) - 0xdev
#### Tests
- (**engine**) pin the RBAC model - top-level router gate + capability matrix - (194acf5) - 0xdev
- (**engine**) scope the minify idempotence property to clean input - (45b4583) - 0xdev
#### Refactoring
- (**engine**) rename the "custom" card style to "goo" - (24f383d) - 0xdev
- (**engine**) extract render_home_inner shared by render_home and the preview - (a1d571d) - 0xdev
- (**web**) tokenize raw accent hexes + enforce the accent lint rule - (a9bb5d7) - 0xdev
- (**web**) localize the media-encoder queue page - (68c7c74) - 0xdev
#### Miscellaneous Chores
- (**deps**) modernize to latest major versions and consolidate - (d95aa5c) - 0xdev
- (**engine**) clear unused-code warnings - (0476159) - 0xdev
- (**security**) document unfixable transitive advisories - (17e6170) - 0xdev
- (**version**) 1.0.0-rc.13 - (f9caaae) - 0xdev
- adopt shared just library - (9c7a11c) - 0xdev
#### Style
- repair the theme-css stylelint gate - (afc80e4) - 0xdev

- - -

## 1.0.0-rc.12 - 2026-06-21
#### Features
- (**api**) /api/v1/convert worker contract with scoped-token auth - (88de90c) - 0xdev
- (**api**) convert-scoped tokens cannot authenticate user routes - (66bc576) - 0xdev
- (**baitai**) relay the hub admin SSE into Sakka's event channel - (2f67947) - 0xdev
- (**baitai**) proxy the admin queue to the hub (list/retry/cancel) - (719a766) - 0xdev
- (**baitai**) hub admin queue carries params, error_log, encoder_online - (c253b81) - 0xdev
- (**baitai**) align hub worker routes so one worker serves both modes - (101b6a4) - 0xdev
- (**baitai**) submit cutover to the hub (opt-in, absolute caps) - (02ee2e4) - 0xdev
- (**baitai**) Sakka->hub submit client (verified against the live hub) - (c91de3a) - 0xdev
- (**baitai**) route every enqueue site through the submit cap authority - (07f17a3) - 0xdev
- (**baitai**) cap authority on the submit side; next_job relays refs - (866acc0) - 0xdev
- (**baitai**) persist submit-time capability refs on baitai_jobs - (ef5785d) - 0xdev
- (**baitai**) byte plane via capability URLs (claim-time minted, worker uses outputs) - (01f9991) - 0xdev
- (**baitai**) unauthenticated capability media endpoints (GET/PUT /media-cap) - (afa9535) - 0xdev
- (**baitai**) media_cap HMAC capability token (read/write, path-scoped, expiring) - (78def43) - 0xdev
- (**baitai**) CLI to mint baitai submit/worker API keys - (8b05d59) - 0xdev
- (**baitai**) authenticated control-plane submit + status API - (4b5e446) - 0xdev
- (**baitai**) control-plane submit/status DTOs in baitai-types - (3c1ca5c) - 0xdev
- (**baitai**) baitai's own API-key store (submit/worker roles) - (e08cf2f) - 0xdev
- (**baitai**) serve AV1/normalized variants for space-card cover videos - (49d3d1f) - 0xdev
- (**baitai**) push live admin-queue updates over SSE - (6507785) - 0xdev
- (**baitai**) serve AV1/normalized MP4 variants for content videos - (e961a17) - 0xdev
- (**baitai**) multi-output jobs + dual MP4/AV1 production - (e4ef60d) - 0xdev
- (**baitai**) cancel a pending/processing job (soft cancel) - (a01a78c) - 0xdev
- (**baitai**) ffprobe source specs on video upload + show in the queue - (f21e8df) - 0xdev
- (**baitai**) video transcoding settings UI + codec-aware CRF clamp - (be5fb26) - 0xdev
- (**baitai**) admin Blender render-submit endpoint - (900f68e) - 0xdev
- (**baitai**) wire Blender through worker + worker-plane handler - (ea86b2a) - 0xdev
- (**baitai**) claim_next filters by worker-advertised kinds - (4ee9a6a) - 0xdev
- (**baitai**) blender render tool (wraps blender -b) - (b5bcb8d) - 0xdev
- (**baitai**) Blender job kind + BlenderParams in the contract - (95f7d4f) - 0xdev
- (**baitai**) admin DTO exposes params, output path, per-attempt error_log - (5c9c386) - 0xdev
- (**baitai**) capture encoder stderr + exit + stage on failure - (a8acd4f) - 0xdev
- (**baitai**) per-attempt error_log on jobs (mark_failed_detailed) - (681f743) - 0xdev
- (**baitai**) instance-admin queue endpoint (list jobs + encoder-online + retry) - (8b28632) - 0xdev
- (**baitai**) DB retry + encoder-online probe for the admin queue - (50979aa) - 0xdev
- (**baitai**) transcode + store video variants end-to-end (worker + contract) - (cf95566) - 0xdev
- (**baitai**) carry VideoParams in the job contract - (db63c45) - 0xdev
- (**baitai**) add params_json to baitai_jobs for video settings snapshot - (3856725) - 0xdev
- (**baitai-hub**) worker + admin planes, binary + key CLI - (e28b45e) - 0xdev
- (**baitai-hub**) control plane + key-auth foundation - (93576e9) - 0xdev
- (**baitai-hub**) the hub's job queue (enqueue/claim/report/admin ops) - (364529d) - 0xdev
- (**baitai-hub**) new standalone hub crate — db foundation + key store - (0bcba98) - 0xdev
- (**content**) themes ship component-chrome defaults in the manifest - (bc0396f) - 0xdev
- (**content**) themes ship layout posture defaults in the manifest - (29282f6) - 0xdev
- (**convert**) worker poll loop + image encode + HTTP client - (de367d5) - 0xdev
- (**convert**) sakka-convert worker CLI skeleton - (8f66da9) - 0xdev
- (**convert**) add sakka-convert-types control-plane contract crate - (522df66) - 0xdev
- (**db**) add api_tokens.scope; gate non-user scopes to admins - (e0df3ae) - 0xdev
- (**db**) convert_jobs queue ops — atomic claim, lease, retry - (f770b76) - 0xdev
- (**db**) add convert_jobs queue table (sqlite + pg) - (cde785c) - 0xdev
- (**db**) per-space card_label + accent_color columns - (7ffc42b) - 0xdev
- (**db**) portal data moves to instance settings - (75b90ae) - 0xdev
- (**db**) layout overrides become explicit (presence = overridden) - (65e4eea) - 0xdev
- (**engine**) enforce ROUTE_POLICIES in middleware (double-gated) - (b27489c) - 0xdev
- (**engine**) promote route-auth policy table to a runtime module - (c952892) - 0xdev
- (**engine**) hero-preview fragment endpoint (real partial, sample items) - (b650cb4) - 0xdev
- (**engine**) confine tinymist to the per-space root (spawn seam + rewrite + URI clamp) - (c3f0e3a) - 0xdev
- (**engine**) pure helpers to confine LSP doc URIs and force initialize root - (0dd7b41) - 0xdev
- (**engine**) redeem LSP ticket into a per-space scope and resolve its root - (d579101) - 0xdev
- (**engine**) bind LSP ticket to a space, gate on per-space write role - (4c333b5) - 0xdev
- (**engine**) home hero section type + validation (catalog hero on the home) - (7f49745) - 0xdev
- (**engine**) render the catalog hero on the home; retire the splash partial - (4852183) - 0xdev
- (**engine**) visibility-safe home_hero_feed (spaces + cross-blog recent) - (2e0b0fb) - 0xdev
- (**engine**) FeaturedItem projection for posts and spaces - (8aaba37) - 0xdev
- (**engine**) hero section-type def + select field control - (a2e18e9) - 0xdev
- (**engine**) hero catalog API endpoints - (da77ef6) - 0xdev
- (**engine**) hero style + decorator preview renderers - (dad6498) - 0xdev
- (**engine**) resolve hero sections into view models - (e7d1b9b) - 0xdev
- (**engine**) hero + decorator catalog resolution - (07c4bc9) - 0xdev
- (**engine**) validate hero section enum props - (5ec0284) - 0xdev
- (**engine**) register hero section type + post demand - (75d91af) - 0xdev
- (**engine**) add HeroSpec/HeroDecoratorSpec manifest catalogs - (109bb15) - 0xdev
- (**engine**) collapse post sections into a posts type + section_style - (8dbf7fc) - 0xdev
- (**engine**) render post-sections through the section-style catalog - (0155467) - 0xdev
- (**engine**) section-style catalog GET + tile-preview routes - (f5ba01c) - 0xdev
- (**engine**) GET/PUT/DELETE /api/themes/{name}/sections/{key} + POST section-preview - (e6f436f) - 0xdev
- (**engine**) section preview render fns + generalize wrap_preview_page - (9492408) - 0xdev
- (**engine**) post-section style model + generic partial + editorial built-in - (55c83b0) - 0xdev
- (**engine**) ad-hoc card preview endpoint for live editing - (ba4df0d) - 0xdev
- (**engine**) PUT/DELETE card-style write surface - (d6d925e) - 0xdev
- (**engine**) GET a card style's structure + CSS for the editor - (92f3e9a) - 0xdev
- (**engine**) CardSpec->TOML block serializer + card CSS reader - (bae3ce0) - 0xdev
- (**engine**) marker-block surgery for CMS-managed card styles - (5358ce8) - 0xdev
- (**engine**) home-spaces preview fragment from the real partial - (811f2fe) - 0xdev
- (**engine**) make the home grid + directories catalog-driven - (b15f931) - 0xdev
- (**engine**) live card-style preview endpoint for the picker - (6e61bde) - 0xdev
- (**engine**) catalog-styles API for the card-style picker - (c218be3) - 0xdev
- (**engine**) complete the goo — a custom card_style with the gooey title - (446beb0) - 0xdev
- (**engine**) cover-less spaces render a live theme-nameplate (og PNG opt-in) - (c295404) - 0xdev
- (**engine**) card body slot tags its face + a card_label slot source - (62383dc) - 0xdev
- (**engine**) named CardSpec catalog ([cards.*]) threaded into the home context - (5c271f9) - 0xdev
- (**engine**) card.html renders a body slot from the face + slot effects - (a50f210) - 0xdev
- (**engine**) extend CardSpec — body region, visual source, slot effects - (ffed2bd) - 0xdev
- (**engine**) render the space grid in one uniform card_style - (ed1ed10) - 0xdev
- (**engine**) CARD_STYLES catalog + resolve_presentation (the card face) - (ace249a) - 0xdev
- (**engine**) curated card animation catalog (drift/aurora/shimmer/mesh) - (b5bea42) - 0xdev
- (**engine**) resolve card_visual onto the space card view-model - (0597f46) - 0xdev
- (**engine**) card_source fields + resolve_card_visual - (0fb9b8d) - 0xdev
- (**engine**) card_source + card_animation columns on spaces - (dc51c12) - 0xdev
- (**engine**) feature cover-display mode - (e17c8a5) - 0xdev
- (**engine**) per-space og:card identity image at build time - (40913ac) - 0xdev
- (**engine**) post_editorial section type + catalog entry - (5e77d81) - 0xdev
- (**engine**) expose card_label + accent_color on SpaceView - (ce0821e) - 0xdev
- (**engine**) frame axis + chapter cover_display preset expansion - (1b8ef97) - 0xdev
- (**engine**) accept + validate per-space card_label and accent_color - (1632564) - 0xdev
- (**engine**) thread card_label + accent_color into SpaceConfig - (516227b) - 0xdev
- (**media**) enqueue video transcode jobs on upload + video.* settings - (3fb4ed7) - 0xdev
- (**media**) ffmpeg video transcode (normalize/optimize/AV1/cap) + variant paths - (19baa69) - 0xdev
- (**media**) keep WebP inline, enqueue AVIF/JXL to the convert queue - (f35c81f) - 0xdev
- (**theme**) rune decorator + focus/carousel hero styles - (97c4026) - 0xdev
- (**theme**) generic hero partial + space_index branch + subnav - (24615a4) - 0xdev
- (**theme**) wrap built-in card styles in editor markers - (4515cf2) - 0xdev
- (**theme**) curated card animation effects (drift/aurora/shimmer/mesh) - (55add88) - 0xdev
- (**theme**) feature card renders by visual kind (cover/video/og) - (8b7ac94) - 0xdev
- (**theme**) feature card styles - (379739a) - 0xdev
- (**theme**) feature card branch + per-space og:image meta - (a5a2e97) - 0xdev
- (**theme**) editorial post-section styles - (1b63fe9) - 0xdev
- (**theme**) editorial post-section partial + dispatch - (5ddf17f) - 0xdev
- (**theme**) chapter card styles (panel, plaque, kicker, accent hover) - (95894a5) - 0xdev
- (**theme**) chapter/panel branch in the spaces grid - (9b017df) - 0xdev
- (**themes**) port editorial/terminal/codex section skins to the generic contract - (a6ee922) - 0xdev
- (**web**) portal hero preview via real-partial fragment; drop renderHeroPreview mirror - (be26fe8) - 0xdev
- (**web**) usePreviewFrame — shared preview doc-shell + iframe flow - (6441ff7) - 0xdev
- (**web**) compile-check i18n message keys - (0a982af) - 0xdev
- (**web**) scope-aware SectionsEditor (shared section list + preview) - (6529c4c) - 0xdev
- (**web**) FieldRenderer (one field-type to control mapping) - (aaa0ea6) - 0xdev
- (**web**) shared renderHeroPreview (one hero client-preview render) - (18518dc) - 0xdev
- (**web**) scope editor LSP to the post's space and enable it for per-space writers - (354776d) - 0xdev
- (**web**) first-class home hero editor (galleries, source dropdown, catalog preview) - (7090a5a) - 0xdev
- (**web**) home hero source labels; accept spaces source on the space hero - (d5bc3e5) - 0xdev
- (**web**) hero authoring row + preview in PortalSurface - (80245db) - 0xdev
- (**web**) hero style + decorator galleries - (eac10e0) - 0xdev
- (**web**) generic per-kind param chips + Blender in the queue - (fa31831) - 0xdev
- (**web**) cache-bust the portal preview's theme assets - (af206be) - 0xdev
- (**web**) section_style picker in the space portal editor - (e35aa3c) - 0xdev
- (**web**) live client-side updates + preview for the baitai queue - (cd2b531) - 0xdev
- (**web**) baitai admin queue page (table + dockable detail + retry) - (aa221a5) - 0xdev
- (**web**) section-style editor page + style library - (6ce7d4c) - 0xdev
- (**web**) parameterize the card editing pieces to serve section authoring - (05f392d) - 0xdev
- (**web**) live preview in the card editor - (2cb7e04) - 0xdev
- (**web**) wire the card editor's four panels + constrain the preview - (e933444) - 0xdev
- (**web**) card Effects — pick-and-see gallery applied per zone - (09f28cf) - 0xdev
- (**web**) card Style editor on CodeMirror - (581f308) - 0xdev
- (**web**) card Size panel — aspect-ratio + density presets - (00ee647) - 0xdev
- (**web**) card Structure as a visual zone stack - (f56d238) - 0xdev
- (**web**) plain-language card vocabulary + SegmentedControl - (1cb92ed) - 0xdev
- (**web**) card style library in Components → Cards (tiles + new/duplicate) - (a272e20) - 0xdev
- (**web**) card editor page (structure + CSS + preview + save) - (37f1285) - 0xdev
- (**web**) raw CSS editor surface for a card style - (e5dd1ec) - 0xdev
- (**web**) card structure editor (allowlisted slots form) - (5ba947e) - 0xdev
- (**web**) card-style API client (get/put/delete + allowlist constants) - (c8d0597) - 0xdev
- (**web**) seed theme-editor home preview from the real partial - (85e9ab3) - 0xdev
- (**web**) catalog-sourced card-style gallery picker - (c5cd2d1) - 0xdev
- (**web**) flag that the Portal live preview approximates space cards - (d1af7a8) - 0xdev
- (**web**) card animation picker (pick-by-seeing gallery) - (b14f91b) - 0xdev
- (**web**) card Source control in Presentation (auto/og/video) - (a4ad775) - 0xdev
- (**web**) expose card_source/card_animation on the space API + settings round-trip - (25f7233) - 0xdev
- (**web**) Feature card option in Presentation - (f545e83) - 0xdev
- (**web**) Chapter card option + kicker/accent/frame controls - (5d00e80) - 0xdev
- (**web**) space Portal — scope-aware landing-page editor - (71055bc) - 0xdev
- (**web**) theme workspace surfaces chrome overrides with reset - (b71af75) - 0xdev
- (**web**) component editor shows value sources with per-key reset - (a55cd84) - 0xdev
- (**web**) portal editor edits instance data, previews per theme - (dfd8c42) - 0xdev
- (**web**) Layout page shows value sources with per-field reset - (c8d6f5b) - 0xdev
- (**web**) make Components and Portal reachable again - (92d94aa) - 0xdev
- card_style prop on the homepage spaces section + editor control - (2be4dd7) - 0xdev
- validate space sections, open them to space admins, expose in contract - (ca5837b) - 0xdev
- components API exposes sources and per-key reset - (8ba08b6) - 0xdev
- component chrome resolves theme manifest defaults - (6d63a0a) - 0xdev
- layout API exposes sources and per-field reset - (f614668) - 0xdev
- builder emits per-theme resolved layout CSS - (0961ef3) - 0xdev
- layout cascade resolution (instance -> theme -> builtin) - (0b32d9e) - 0xdev
- card style inherits from the theme - (07f25a9) - 0xdev
- composable per-space card presentation - (58926f1) - 0xdev
#### Bug Fixes
- (**baitai**) gate control-plane submit to existing, in-bounds media - (893d33f) - 0xdev
- (**baitai**) bound hub I/O and the SSE relay against a hostile/slow hub - (12ba885) - 0xdev
- (**baitai**) per-API-key rate limit on the worker plane (security) - (8307343) - 0xdev
- (**baitai**) per-user in-flight job quota to bound queue flooding (security) - (baba0a5) - 0xdev
- (**baitai**) hard timeout on encode/render subprocesses (security) - (92be036) - 0xdev
- (**baitai**) validate engine + media_filename at the boundary (security) - (54d7afd) - 0xdev
- (**baitai**) image encoders report tool-missing vs not-smaller (avif skips when not beneficial) - (c0a2b29) - 0xdev
- (**baitai**) skip non-beneficial jxl variants instead of failing the job - (71fb57f) - 0xdev
- (**baitai**) preserve probe_json on move/migrate, fix canceled badge + av1 crf slider - (1ca967a) - 0xdev
- (**baitai-hub**) harden claim race, quota submits, stop error leakage - (1118130) - 0xdev
- (**changelog**) collapse duplicate sections from legacy bumps - (da2d11e) - 0xdev
- (**deps**) bump git2 0.20.4 -> 0.21.0 for RUSTSEC-2026-0183/0184 - (a27c945) - 0xdev
- (**engine**) map file:/// URIs to absolute paths on Unix - (5c7e1fe) - 0xdev
- (**engine**) route binary LSP frames through the same per-space enforcement - (c64e8a4) - 0xdev
- (**engine**) preview tiles use the theme --bg so dark themes render accurately - (d33e9a1) - 0xdev
- (**engine**) resolve the section/card catalog across the theme inheritance chain - (40e1bf8) - 0xdev
- (**engine**) write card-style files atomically - (03250d0) - 0xdev
- (**engine**) card preview inlines theme CSS instead of linking /static - (927ee0d) - 0xdev
- (**engine**) reject marker injection in card CSS + failure-safe write order - (b3a5e76) - 0xdev
- (**engine**) enforce card_source/card_animation against their catalogs - (38c9d29) - 0xdev
- (**engine**) serve preview tokens for their full TTL, not single-use - (e1e6859) - 0xdev
- (**media**) cap encoder output reads to bound runaway memory - (ac490cf) - 0xdev
- (**media**) bound image decode (pixel-bomb guard) + disable blender autoexec - (8d803a1) - 0xdev
- (**test**) update space-portal spec for the posts/masthead/hero catalog - (c161a2f) - 0xdev
- (**test**) correct hero e2e (real add-chip, post-save rebuild, populated draft check) - (0e18fff) - 0xdev
- (**theme**) scope hero carousel CSS + fix dark-theme rendering - (72833e5) - 0xdev
- (**theme**) dark-theme-safe tokens for hero badge + nav pill - (422ac42) - 0xdev
- (**theme**) pause carousel autoplay under reduced-motion; marquee tap fallback - (f4943f3) - 0xdev
- (**theme**) use a stable dark token for hero panels (dark-theme safe) - (7223107) - 0xdev
- (**theme**) drop unused ::after on animation cards; clarify fs.allow comment - (47a2d4b) - 0xdev
- (**theme**) editorial card stays editorial on hover - (67cec27) - 0xdev
- (**themes**) editorial lead uses column-gap so the feature span stays compact - (9e81c09) - 0xdev
- (**web**) portal hero preview shows skeleton on failed fetch + self-heals - (723afd0) - 0xdev
- (**web**) preview render resolves after the iframe swap - (95e5501) - 0xdev
- (**web**) escape title/bodyClass in preview doc-shell - (f98ea34) - 0xdev
- (**web**) restore space preset thumbnails; stabilize preview cache-bust - (fe6641a) - 0xdev
- (**web**) SectionsEditor re-homes layoutFields visibility + coercion tests - (160cc9a) - 0xdev
- (**web**) FieldRenderer uses ToggleSwitch for booleans (home parity) - (8426d31) - 0xdev
- (**web**) renderHeroPreview renders the hero top-bar when set - (c899073) - 0xdev
- (**web**) resolve per-space LSP permission before editor init (close enable race) - (f3ec6f3) - 0xdev
- (**web**) home hero preview solid sidebar + marquee band; enforce render test - (9894703) - 0xdev
- (**web**) point dev proxies at 127.0.0.1, not localhost - (972ad5e) - 0xdev
- (**web**) correct baitai video poster URL + scoped media paths - (a9528b5) - 0xdev
- (**web**) splitCardCss strips only the managed block it reads - (6b4f1ec) - 0xdev
- (**web**) make the card structure editor keyboard-operable - (8ca3843) - 0xdev
- (**web**) card editor data integrity on save + cross-card navigation - (e474dbf) - 0xdev
- (**web**) card editor switches to edit mode in place after first save - (b5ab117) - 0xdev
- (**web**) keep deco style-injection in lockstep with the rendered layers - (abef757) - 0xdev
- (**web**) card preview frame auto-sizes to content (no scroll overflow) - (cd3cc19) - 0xdev
- (**web**) card default-style picker is catalog-driven (drop stale enum) - (bcd7ab1) - 0xdev
- (**web**) theme-editor home preview uses the universal card contract - (cbffdd7) - 0xdev
- (**web**) component editor back target + e2e ported to the cascade contract - (4a57b33) - 0xdev
- (**web**) cap the Reading Width slider at Content Max Width - (dd10a66) - 0xdev
- (**web**) use relative asset URLs in the portal preview document - (3089455) - 0xdev
- (**web**) portal preview goes through the nonce-injecting endpoint - (6383c49) - 0xdev
- (**web**) drop the house/room metaphor from shell copy - (e922abb) - 0xdev
- harden the card-style preview surface - (a5d8ffe) - 0xdev
- server-side Portal preview rendered a non-existent template - (6de9d90) - 0xdev
- portal edits land in the store the build reads - (712551e) - 0xdev
- repair the Layout settings - (a6614ce) - 0xdev
- restore the registration settings surface - (2a6d85f) - 0xdev
#### Performance Improvements
- (**engine**) compute home post/space lists once per render - (3c83e68) - 0xdev
- (**engine**) cache the parsed template engine for live preview - (e6904a8) - 0xdev
#### Documentation
- (**baitai**) hub operator guide + clarify worker cutover flags - (39eaeeb) - 0xdev
- (**baitai**) README + JobKind doc reflect shipped video support - (9647312) - 0xdev
- (**convert**) document wire DTOs, JXL quality placeholder, and cjxl requirement - (171af8e) - 0xdev
- (**convert**) operator guide + verification notes - (84c1e08) - 0xdev
- (**engine**) correct auth-level + card-preview-test comments for middleware gating - (eb041ae) - 0xdev
- (**engine**) correct hero-preview Auth-gate rationale - (74d22b5) - 0xdev
- (**engine**) fix lsp_tickets field comment (value is LspTicket, not Instant) - (d1a93a5) - 0xdev
- (**engine**) document hero enum validation + flag home/space hero name collision - (3e03144) - 0xdev
#### Tests
- (**engine**) re-home space-RBAC unit tests onto the HTTP level - (5b3ff46) - 0xdev
- (**engine**) retarget admin RBAC regression guards at the policy table - (7583952) - 0xdev
- (**engine**) key route-coverage tests on (method, path) - (da6f9bb) - 0xdev
- (**engine**) trim unused policy imports in auth_enforcement - (f00393d) - 0xdev
- (**engine**) mark POST /auth/lsp-ticket HandlerGated (per-space write gate) - (ed42f2f) - 0xdev
- (**engine**) HTTP-level witness for GET /media private-file filter - (088f3aa) - 0xdev
- (**engine**) mark dynamic gates HandlerGated + lock behavioral coverage - (6dcf3d5) - 0xdev
- (**engine**) keep git content-read routes Auth (multi-gate, not SpaceRead) - (2caab61) - 0xdev
- (**engine**) relabel global-admin + per-space routes to true levels - (48e822c) - 0xdev
- (**engine**) extend AuthLevel with space + handler-gated levels - (c67688a) - 0xdev
- (**engine**) assert LSP rootUri is well-formed (catches \\?\ leak) - (c5e0027) - 0xdev
- (**engine**) pin LSP URI-containment symlink-escape contract - (a699f3f) - 0xdev
- (**engine**) tighten LSP ticket redemption assertion; clarify scope error - (0118bfc) - 0xdev
- (**engine**) home hero limit bounds rejected (0/101) and accepted (50) - (f3b0a3c) - 0xdev
- (**engine**) restore catalog field-name allowlist incl. hero fields - (a5ee14d) - 0xdev
- (**engine**) pin the card allowlists to their TypeScript mirror - (51ac745) - 0xdev
- (**engine**) card_source validation test follows the populated catalog - (af9bb09) - 0xdev
- (**web**) assert hero section's real props reach the fragment endpoint - (e315529) - 0xdev
- (**web**) @heavy e2e for per-space scoped editor LSP - (4c72eea) - 0xdev
- (**web**) e2e home hero workflow + draft exclusion - (05fdc24) - 0xdev
- (**web**) enable card-identity @heavy e2e; drop superseded Chapter test - (ca32b8c) - 0xdev
- (**web**) align space-portal e2e with the collapsed posts model - (033e71c) - 0xdev
- (**web**) e2e hero authoring round-trip + draft exclusion - (749eefa) - 0xdev
- (**web**) drop dead web/dist copy from the e2e fixture (frontend is embedded) - (1193a6b) - 0xdev
- (**web**) align PortalSurface tests with the collapsed posts model - (9cae57c) - 0xdev
- (**web**) e2e for the baitai admin queue (render, diagnostics, retry round-trip) - (154861d) - 0xdev
- (**web**) cover grain-only and hidden-grain edges for domDecoLayers - (3e02d24) - 0xdev
- (**web**) e2e — author a Chapter-like card, see it in the catalog, persist - (5612b96) - 0xdev
- (**web**) retarget the card-identity e2e specs to the universal partial - (68d90fb) - 0xdev
- (**web**) card-identity animation source e2e - (22be279) - 0xdev
- (**web**) card-identity source axis e2e (og overrides cover) - (0891513) - 0xdev
- (**web**) card-identity floor e2e (feature card + per-space og:card) - (b0289d9) - 0xdev
- (**web**) chapter + editorial card-pattern vitest + e2e - (871051b) - 0xdev
- (**web**) space Portal e2e — full edit/save/persist loop - (eafeac9) - 0xdev
#### Build system
- move cargo profiles to workspace root + slim dev debuginfo - (2e935b1) - 0xdev
#### Refactoring
- (**baitai**) move admin contract DTOs to the shared baitai-types crate - (9696816) - 0xdev
- (**baitai**) rename convert subsystem to baitai (crates, queue, contract, routes, scope) - (379f79d) - 0xdev
- (**engine**) drop redundant in-handler admin gates in media/baitai admin - (6f767fb) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin content mgmt - (087d009) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin security/users - (7ef4e63) - 0xdev
- (**engine**) drop redundant in-handler admin gates in lib/components/portal - (dcac9dc) - 0xdev
- (**engine**) drop redundant in-handler admin gates in content/settings core - (b6f7061) - 0xdev
- (**engine**) drop redundant in-handler admin gates in themes (middleware enforces) - (b949c3c) - 0xdev
- (**engine**) drop redundant in-handler space gates (middleware enforces) - (79f5ec8) - 0xdev
- (**engine**) dedup LSP rootUri via shared path_to_file_uri; reject file:// authority - (d28690c) - 0xdev
- (**engine**) render hero from FeaturedItem; resolve_hero by key - (f73711a) - 0xdev
- (**engine**) HeroMode::as_str() replaces Debug-format at 4 sites - (8fb6a82) - 0xdev
- (**engine**) retire the unused layout_*.html partials and their CSS - (c16a1ab) - 0xdev
- (**engine**) retire the bespoke section_post_*.html partials - (17e1aad) - 0xdev
- (**engine**) rename validate_card_key → validate_style_key - (42c4fe3) - 0xdev
- (**engine**) delete the render-dead cover_display / card_custom plumbing - (5db519d) - 0xdev
- (**engine**) render the directory pages through the universal CardSpec partial - (8d70765) - 0xdev
- (**engine**) render the minimal card via the universal CardSpec partial - (45b71e7) - 0xdev
- (**engine**) render the dominant card via the universal CardSpec partial - (211c5de) - 0xdev
- (**engine**) render the gallery card via the universal CardSpec partial - (1bdb866) - 0xdev
- (**engine**) render the chapter card via the universal CardSpec partial - (8de948a) - 0xdev
- (**theme**) delete the dead bespoke card CSS superseded by the partial - (c20ae0c) - 0xdev
- (**web**) localize shared UI primitive defaults and labels - (2e16057) - 0xdev
- (**web**) localize shared UI primitives - (e44325b) - 0xdev
- (**web**) localize editor blocks and shared modals/galleries - (3b4006f) - 0xdev
- (**web**) localize the admin pages - (46ab86f) - 0xdev
- (**web**) SectionsEditor renders through usePreviewFrame - (756b54d) - 0xdev
- (**web**) localize the kanri admin shell - (0f8d756) - 0xdev
- (**web**) localize settings, theme, and component-editor panels - (d83de2f) - 0xdev
- (**web**) FixturePreview renders through usePreviewFrame - (aeccf70) - 0xdev
- (**web**) localize content, library, and card-editor components - (b929da6) - 0xdev
- (**web**) localize the content filter bar - (1803871) - 0xdev
- (**web**) HomeSectionsPage delegates sections to SectionsEditor - (e4bfa7a) - 0xdev
- (**web**) PortalSurface delegates to SectionsEditor - (b1837c7) - 0xdev
- (**web**) extract useStyleEditor from the card + section editors - (6820b16) - 0xdev
- (**web**) effects panel reuses SegmentedControl + stable target - (e4372d9) - 0xdev
- (**web**) card editor on UiEditor panel rail (Structure/Style/Effects) - (4af97c7) - 0xdev
- (**web**) card structure editor uses OptionSelect + icon buttons - (dbd286b) - 0xdev
- (**web**) drop Components from the global nav rail - (872adb1) - 0xdev
- (**web**) Presentation keeps card identity; Portal owns page layout - (1a38096) - 0xdev
- dissolve render-dead per-space card-style columns - (eef62d6) - 0xdev
#### Miscellaneous Chores
- (**deps**) swap cookie-chain exemptions for trusted audits - (89735f9) - 0xdev
- (**deps**) vet-exempt the ureq-3 cookie chain - (78e5c71) - 0xdev
- (**supply-chain**) certify wait-timeout 0.2.1 safe-to-deploy - (9f1ea47) - 0xdev
- (**version**) 1.0.0-rc.12 - (98d11e4) - 0xdev
- (**web**) bump vite to 7.3.5 + force js-yaml >=4.2.0 (security) - (b27912c) - 0xdev
- clear feature-card-removal leftovers - (639ebbf) - 0xdev
- drop the stale tracked engine/themes/default artifact - (2d4804f) - 0xdev
#### Style
- (**web**) card-style tiles use admin tokens (dark mode) - (a9ada58) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.11 - (369e61c) - 0xdev
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## 1.0.0-rc.13 - 2026-07-14
#### Features
- (**engine**) confine blender render (sandbox slice 2) - (6471450) - 0xdev
- (**engine**) confine render subprocesses (sandbox slice 1, clean tools) - (4cbee73) - 0xdev
- (**engine**) backdrop layer - top artwork that bleeds into the page - (cf30524) - 0xdev
- (**engine**) section field schema carries grouping + control hints - (4d30903) - 0xdev
- (**engine**) plumb home section layout to a data-layout attribute - (4f52449) - 0xdev
- (**engine**) POST /home-sections/render — 1:1 home preview token - (e45fb69) - 0xdev
- (**engine**) render_home_preview — full home from unsaved sections+chrome, forced mode - (fddf2fb) - 0xdev
- (**theme**) post-card layout arrangements for home sections - (fbf12cf) - 0xdev
- (**theme**) space-card layout arrangements + list/masonry normalization - (7da3241) - 0xdev
- (**web**) adopt eslint (essential tier) and fix its findings - (3980b69) - 0xdev
- (**web**) Backdrop section in the theme editor's Background panel - (b6e99ee) - 0xdev
- (**web**) sections editor renders schema field groups - (b790bc8) - 0xdev
- (**web**) card-style picker becomes a trigger + full-screen modal - (b92796e) - 0xdev
- (**web**) EditorDialog gains a full-screen size - (7f0daf6) - 0xdev
- (**web**) number fields use an admin-styled stepper, not the native spinner - (be3a84b) - 0xdev
- (**web**) theme-token lint catches white keyword + raw accent hexes - (e22141f) - 0xdev
- (**web**) card-style picker shows whole card scaled to fit - (739ec81) - 0xdev
- (**web**) home portal preview renders 1:1 via /home-sections/render - (14a2dc0) - 0xdev
- (**web**) renderHomePreview client + usePreviewFrame.renderToken - (227d32b) - 0xdev
- (**web**) FixturePreview in-preview toggle + theme-editor mode control - (f3d0912) - 0xdev
- (**web**) picker preview galleries follow admin dark mode - (ffc96b9) - 0xdev
- (**web**) catch raw grays in scoped <style>, sweep chrome to tokens - (7155193) - 0xdev
- (**web**) dark-mode portal editor chrome + reactive live preview - (1febbda) - 0xdev
#### Bug Fixes
- (**engine**) sign private media URLs on the S3 backend - (b1b5575) - 0xdev
- (**engine**) extend the IP firewall and rate limit to the public surface - (c2c18c9) - 0xdev
- (**engine**) resolve the real client IP across all firewall consumers - (f66c462) - 0xdev
- (**engine**) derive stored media Content-Type from the validated extension - (2b306fc) - 0xdev
- (**engine**) floor admin-WAN MFA to Required even when policy says Exempt - (9fc8f63) - 0xdev
- (**engine**) enforce the admin-WAN MFA floor on OIDC login - (287ad48) - 0xdev
- (**engine**) revoke DB sessions on password change and admin reset - (51430a2) - 0xdev
- (**engine**) roll back a media upload when its row insert fails - (e4bfcf0) - 0xdev
- (**engine**) gate private .webp/.avif originals in the media serve path - (b12af9d) - 0xdev
- (**engine**) validate category color at the write boundary - (c510f96) - 0xdev
- (**engine**) default-deny the tinymist LSP proxy to an editor allow-list - (ea40096) - 0xdev
- (**engine**) close user-CSS addon sandbox bypasses - (9b8461b) - 0xdev
- (**engine**) close RBAC gaps from the Phase 2 audit - (8797716) - 0xdev
- (**engine**) harden admin bootstrap, invitation redemption, and setup - (3d38299) - 0xdev
- (**engine**) cap the regenerable variant cache to bound disk growth - (d368cac) - 0xdev
- (**engine**) harden baitai job-submit against backend spoofing and queue flooding - (d2c8fa5) - 0xdev
- (**engine**) minify CSS through a real parser, not a text stripper - (bb14546) - 0xdev
- (**engine**) keep the archcard rule out of its own comment - (29113d7) - 0xdev
- (**engine**) stop masonry flattening space cards to display:block - (273ee8c) - 0xdev
- (**engine**) honor absolute media URLs and alias legacy card style - (e1d8daa) - 0xdev
- (**engine**) guard home preview endpoints and cache content graph - (6589f59) - 0xdev
- (**engine**) validate space section colors against CSS injection - (e68fc83) - 0xdev
- (**engine**) enforce auth-policy coverage for merged sub-routers - (cf88a12) - 0xdev
- (**engine**) broadsheet layout renders an actual newspaper front page - (55f9709) - 0xdev
- (**engine**) catalog preview tiles are briefly browser-cacheable - (a2a59e3) - 0xdev
- (**engine**) validate section bg_color as hex or named color - (26e30d5) - 0xdev
- (**engine**) cache templates and cap sections on the home render endpoint - (bec7fee) - 0xdev
- (**engine**) home grid renders any catalog card style, not a legacy list - (183ab27) - 0xdev
- (**preview**) extract store_preview_html helper; apply eviction to render_home_endpoint - (2885819) - 0xdev
- (**theme**) normalize all card styles in list/masonry/broadsheet layouts - (1d7cc0d) - 0xdev
- (**web**) give hand-rolled admin inputs the input-base tokens - (ecf385d) - 0xdev
- (**web**) scan .ts nav registries so their icon classes ship - (c7fbc03) - 0xdev
- (**web**) drop dead renderers, add number entry, fix i18n placeholder - (d8a6282) - 0xdev
- (**web**) sequence-guard the preview iframe and revoke blobs - (cb45a3a) - 0xdev
- (**web**) theme editor's palette seed uses ColorSeedInput - (1ee88a2) - 0xdev
- (**web**) seeded schema defaults don't count as set for group disclosure - (f099dad) - 0xdev
- (**web**) picker stage frames preload once; picking swaps instantly - (f2c7f70) - 0xdev
- (**web**) login honors dark mode and never paints pitch black - (4758eea) - 0xdev
- (**web**) gradient-stop hover ring uses the admin accent token - (5dec297) - 0xdev
- correct backdrop and background-effect editing - (bef361f) - 0xdev
- hero mascot actually renders, anchors, and flips - (7bfebf0) - 0xdev
#### Performance Improvements
- (**web**) precompile locale messages with unplugin-vue-i18n - (ac4505c) - 0xdev
#### Documentation
- (**engine**) confinement is Linux-only by design, not a pending Windows TODO - (3388602) - 0xdev
- (**engine**) mark CARD_STYLES as not a render gate - (e4c4c21) - 0xdev
#### Tests
- (**engine**) pin the RBAC model - top-level router gate + capability matrix - (194acf5) - 0xdev
- (**engine**) scope the minify idempotence property to clean input - (45b4583) - 0xdev
#### Refactoring
- (**engine**) rename the "custom" card style to "goo" - (24f383d) - 0xdev
- (**engine**) extract render_home_inner shared by render_home and the preview - (a1d571d) - 0xdev
- (**web**) tokenize raw accent hexes + enforce the accent lint rule - (a9bb5d7) - 0xdev
- (**web**) localize the media-encoder queue page - (68c7c74) - 0xdev
#### Miscellaneous Chores
- (**deps**) modernize to latest major versions and consolidate - (d95aa5c) - 0xdev
- (**engine**) clear unused-code warnings - (0476159) - 0xdev
- (**security**) document unfixable transitive advisories - (17e6170) - 0xdev
- adopt shared just library - (9c7a11c) - 0xdev
#### Style
- repair the theme-css stylelint gate - (afc80e4) - 0xdev

- - -

## 1.0.0-rc.12 - 2026-06-21
#### Features
- (**api**) /api/v1/convert worker contract with scoped-token auth - (88de90c) - 0xdev
- (**api**) convert-scoped tokens cannot authenticate user routes - (66bc576) - 0xdev
- (**baitai**) relay the hub admin SSE into Sakka's event channel - (2f67947) - 0xdev
- (**baitai**) proxy the admin queue to the hub (list/retry/cancel) - (719a766) - 0xdev
- (**baitai**) hub admin queue carries params, error_log, encoder_online - (c253b81) - 0xdev
- (**baitai**) align hub worker routes so one worker serves both modes - (101b6a4) - 0xdev
- (**baitai**) submit cutover to the hub (opt-in, absolute caps) - (02ee2e4) - 0xdev
- (**baitai**) Sakka->hub submit client (verified against the live hub) - (c91de3a) - 0xdev
- (**baitai**) route every enqueue site through the submit cap authority - (07f17a3) - 0xdev
- (**baitai**) cap authority on the submit side; next_job relays refs - (866acc0) - 0xdev
- (**baitai**) persist submit-time capability refs on baitai_jobs - (ef5785d) - 0xdev
- (**baitai**) byte plane via capability URLs (claim-time minted, worker uses outputs) - (01f9991) - 0xdev
- (**baitai**) unauthenticated capability media endpoints (GET/PUT /media-cap) - (afa9535) - 0xdev
- (**baitai**) media_cap HMAC capability token (read/write, path-scoped, expiring) - (78def43) - 0xdev
- (**baitai**) CLI to mint baitai submit/worker API keys - (8b05d59) - 0xdev
- (**baitai**) authenticated control-plane submit + status API - (4b5e446) - 0xdev
- (**baitai**) control-plane submit/status DTOs in baitai-types - (3c1ca5c) - 0xdev
- (**baitai**) baitai's own API-key store (submit/worker roles) - (e08cf2f) - 0xdev
- (**baitai**) serve AV1/normalized variants for space-card cover videos - (49d3d1f) - 0xdev
- (**baitai**) push live admin-queue updates over SSE - (6507785) - 0xdev
- (**baitai**) serve AV1/normalized MP4 variants for content videos - (e961a17) - 0xdev
- (**baitai**) multi-output jobs + dual MP4/AV1 production - (e4ef60d) - 0xdev
- (**baitai**) cancel a pending/processing job (soft cancel) - (a01a78c) - 0xdev
- (**baitai**) ffprobe source specs on video upload + show in the queue - (f21e8df) - 0xdev
- (**baitai**) video transcoding settings UI + codec-aware CRF clamp - (be5fb26) - 0xdev
- (**baitai**) admin Blender render-submit endpoint - (900f68e) - 0xdev
- (**baitai**) wire Blender through worker + worker-plane handler - (ea86b2a) - 0xdev
- (**baitai**) claim_next filters by worker-advertised kinds - (4ee9a6a) - 0xdev
- (**baitai**) blender render tool (wraps blender -b) - (b5bcb8d) - 0xdev
- (**baitai**) Blender job kind + BlenderParams in the contract - (95f7d4f) - 0xdev
- (**baitai**) admin DTO exposes params, output path, per-attempt error_log - (5c9c386) - 0xdev
- (**baitai**) capture encoder stderr + exit + stage on failure - (a8acd4f) - 0xdev
- (**baitai**) per-attempt error_log on jobs (mark_failed_detailed) - (681f743) - 0xdev
- (**baitai**) instance-admin queue endpoint (list jobs + encoder-online + retry) - (8b28632) - 0xdev
- (**baitai**) DB retry + encoder-online probe for the admin queue - (50979aa) - 0xdev
- (**baitai**) transcode + store video variants end-to-end (worker + contract) - (cf95566) - 0xdev
- (**baitai**) carry VideoParams in the job contract - (db63c45) - 0xdev
- (**baitai**) add params_json to baitai_jobs for video settings snapshot - (3856725) - 0xdev
- (**baitai-hub**) worker + admin planes, binary + key CLI - (e28b45e) - 0xdev
- (**baitai-hub**) control plane + key-auth foundation - (93576e9) - 0xdev
- (**baitai-hub**) the hub's job queue (enqueue/claim/report/admin ops) - (364529d) - 0xdev
- (**baitai-hub**) new standalone hub crate — db foundation + key store - (0bcba98) - 0xdev
- (**content**) themes ship component-chrome defaults in the manifest - (bc0396f) - 0xdev
- (**content**) themes ship layout posture defaults in the manifest - (29282f6) - 0xdev
- (**convert**) worker poll loop + image encode + HTTP client - (de367d5) - 0xdev
- (**convert**) sakka-convert worker CLI skeleton - (8f66da9) - 0xdev
- (**convert**) add sakka-convert-types control-plane contract crate - (522df66) - 0xdev
- (**db**) add api_tokens.scope; gate non-user scopes to admins - (e0df3ae) - 0xdev
- (**db**) convert_jobs queue ops — atomic claim, lease, retry - (f770b76) - 0xdev
- (**db**) add convert_jobs queue table (sqlite + pg) - (cde785c) - 0xdev
- (**db**) per-space card_label + accent_color columns - (7ffc42b) - 0xdev
- (**db**) portal data moves to instance settings - (75b90ae) - 0xdev
- (**db**) layout overrides become explicit (presence = overridden) - (65e4eea) - 0xdev
- (**engine**) enforce ROUTE_POLICIES in middleware (double-gated) - (b27489c) - 0xdev
- (**engine**) promote route-auth policy table to a runtime module - (c952892) - 0xdev
- (**engine**) hero-preview fragment endpoint (real partial, sample items) - (b650cb4) - 0xdev
- (**engine**) confine tinymist to the per-space root (spawn seam + rewrite + URI clamp) - (c3f0e3a) - 0xdev
- (**engine**) pure helpers to confine LSP doc URIs and force initialize root - (0dd7b41) - 0xdev
- (**engine**) redeem LSP ticket into a per-space scope and resolve its root - (d579101) - 0xdev
- (**engine**) bind LSP ticket to a space, gate on per-space write role - (4c333b5) - 0xdev
- (**engine**) home hero section type + validation (catalog hero on the home) - (7f49745) - 0xdev
- (**engine**) render the catalog hero on the home; retire the splash partial - (4852183) - 0xdev
- (**engine**) visibility-safe home_hero_feed (spaces + cross-blog recent) - (2e0b0fb) - 0xdev
- (**engine**) FeaturedItem projection for posts and spaces - (8aaba37) - 0xdev
- (**engine**) hero section-type def + select field control - (a2e18e9) - 0xdev
- (**engine**) hero catalog API endpoints - (da77ef6) - 0xdev
- (**engine**) hero style + decorator preview renderers - (dad6498) - 0xdev
- (**engine**) resolve hero sections into view models - (e7d1b9b) - 0xdev
- (**engine**) hero + decorator catalog resolution - (07c4bc9) - 0xdev
- (**engine**) validate hero section enum props - (5ec0284) - 0xdev
- (**engine**) register hero section type + post demand - (75d91af) - 0xdev
- (**engine**) add HeroSpec/HeroDecoratorSpec manifest catalogs - (109bb15) - 0xdev
- (**engine**) collapse post sections into a posts type + section_style - (8dbf7fc) - 0xdev
- (**engine**) render post-sections through the section-style catalog - (0155467) - 0xdev
- (**engine**) section-style catalog GET + tile-preview routes - (f5ba01c) - 0xdev
- (**engine**) GET/PUT/DELETE /api/themes/{name}/sections/{key} + POST section-preview - (e6f436f) - 0xdev
- (**engine**) section preview render fns + generalize wrap_preview_page - (9492408) - 0xdev
- (**engine**) post-section style model + generic partial + editorial built-in - (55c83b0) - 0xdev
- (**engine**) ad-hoc card preview endpoint for live editing - (ba4df0d) - 0xdev
- (**engine**) PUT/DELETE card-style write surface - (d6d925e) - 0xdev
- (**engine**) GET a card style's structure + CSS for the editor - (92f3e9a) - 0xdev
- (**engine**) CardSpec->TOML block serializer + card CSS reader - (bae3ce0) - 0xdev
- (**engine**) marker-block surgery for CMS-managed card styles - (5358ce8) - 0xdev
- (**engine**) home-spaces preview fragment from the real partial - (811f2fe) - 0xdev
- (**engine**) make the home grid + directories catalog-driven - (b15f931) - 0xdev
- (**engine**) live card-style preview endpoint for the picker - (6e61bde) - 0xdev
- (**engine**) catalog-styles API for the card-style picker - (c218be3) - 0xdev
- (**engine**) complete the goo — a custom card_style with the gooey title - (446beb0) - 0xdev
- (**engine**) cover-less spaces render a live theme-nameplate (og PNG opt-in) - (c295404) - 0xdev
- (**engine**) card body slot tags its face + a card_label slot source - (62383dc) - 0xdev
- (**engine**) named CardSpec catalog ([cards.*]) threaded into the home context - (5c271f9) - 0xdev
- (**engine**) card.html renders a body slot from the face + slot effects - (a50f210) - 0xdev
- (**engine**) extend CardSpec — body region, visual source, slot effects - (ffed2bd) - 0xdev
- (**engine**) render the space grid in one uniform card_style - (ed1ed10) - 0xdev
- (**engine**) CARD_STYLES catalog + resolve_presentation (the card face) - (ace249a) - 0xdev
- (**engine**) curated card animation catalog (drift/aurora/shimmer/mesh) - (b5bea42) - 0xdev
- (**engine**) resolve card_visual onto the space card view-model - (0597f46) - 0xdev
- (**engine**) card_source fields + resolve_card_visual - (0fb9b8d) - 0xdev
- (**engine**) card_source + card_animation columns on spaces - (dc51c12) - 0xdev
- (**engine**) feature cover-display mode - (e17c8a5) - 0xdev
- (**engine**) per-space og:card identity image at build time - (40913ac) - 0xdev
- (**engine**) post_editorial section type + catalog entry - (5e77d81) - 0xdev
- (**engine**) expose card_label + accent_color on SpaceView - (ce0821e) - 0xdev
- (**engine**) frame axis + chapter cover_display preset expansion - (1b8ef97) - 0xdev
- (**engine**) accept + validate per-space card_label and accent_color - (1632564) - 0xdev
- (**engine**) thread card_label + accent_color into SpaceConfig - (516227b) - 0xdev
- (**media**) enqueue video transcode jobs on upload + video.* settings - (3fb4ed7) - 0xdev
- (**media**) ffmpeg video transcode (normalize/optimize/AV1/cap) + variant paths - (19baa69) - 0xdev
- (**media**) keep WebP inline, enqueue AVIF/JXL to the convert queue - (f35c81f) - 0xdev
- (**theme**) rune decorator + focus/carousel hero styles - (97c4026) - 0xdev
- (**theme**) generic hero partial + space_index branch + subnav - (24615a4) - 0xdev
- (**theme**) wrap built-in card styles in editor markers - (4515cf2) - 0xdev
- (**theme**) curated card animation effects (drift/aurora/shimmer/mesh) - (55add88) - 0xdev
- (**theme**) feature card renders by visual kind (cover/video/og) - (8b7ac94) - 0xdev
- (**theme**) feature card styles - (379739a) - 0xdev
- (**theme**) feature card branch + per-space og:image meta - (a5a2e97) - 0xdev
- (**theme**) editorial post-section styles - (1b63fe9) - 0xdev
- (**theme**) editorial post-section partial + dispatch - (5ddf17f) - 0xdev
- (**theme**) chapter card styles (panel, plaque, kicker, accent hover) - (95894a5) - 0xdev
- (**theme**) chapter/panel branch in the spaces grid - (9b017df) - 0xdev
- (**themes**) port editorial/terminal/codex section skins to the generic contract - (a6ee922) - 0xdev
- (**web**) portal hero preview via real-partial fragment; drop renderHeroPreview mirror - (be26fe8) - 0xdev
- (**web**) usePreviewFrame — shared preview doc-shell + iframe flow - (6441ff7) - 0xdev
- (**web**) compile-check i18n message keys - (0a982af) - 0xdev
- (**web**) scope-aware SectionsEditor (shared section list + preview) - (6529c4c) - 0xdev
- (**web**) FieldRenderer (one field-type to control mapping) - (aaa0ea6) - 0xdev
- (**web**) shared renderHeroPreview (one hero client-preview render) - (18518dc) - 0xdev
- (**web**) scope editor LSP to the post's space and enable it for per-space writers - (354776d) - 0xdev
- (**web**) first-class home hero editor (galleries, source dropdown, catalog preview) - (7090a5a) - 0xdev
- (**web**) home hero source labels; accept spaces source on the space hero - (d5bc3e5) - 0xdev
- (**web**) hero authoring row + preview in PortalSurface - (80245db) - 0xdev
- (**web**) hero style + decorator galleries - (eac10e0) - 0xdev
- (**web**) generic per-kind param chips + Blender in the queue - (fa31831) - 0xdev
- (**web**) cache-bust the portal preview's theme assets - (af206be) - 0xdev
- (**web**) section_style picker in the space portal editor - (e35aa3c) - 0xdev
- (**web**) live client-side updates + preview for the baitai queue - (cd2b531) - 0xdev
- (**web**) baitai admin queue page (table + dockable detail + retry) - (aa221a5) - 0xdev
- (**web**) section-style editor page + style library - (6ce7d4c) - 0xdev
- (**web**) parameterize the card editing pieces to serve section authoring - (05f392d) - 0xdev
- (**web**) live preview in the card editor - (2cb7e04) - 0xdev
- (**web**) wire the card editor's four panels + constrain the preview - (e933444) - 0xdev
- (**web**) card Effects — pick-and-see gallery applied per zone - (09f28cf) - 0xdev
- (**web**) card Style editor on CodeMirror - (581f308) - 0xdev
- (**web**) card Size panel — aspect-ratio + density presets - (00ee647) - 0xdev
- (**web**) card Structure as a visual zone stack - (f56d238) - 0xdev
- (**web**) plain-language card vocabulary + SegmentedControl - (1cb92ed) - 0xdev
- (**web**) card style library in Components → Cards (tiles + new/duplicate) - (a272e20) - 0xdev
- (**web**) card editor page (structure + CSS + preview + save) - (37f1285) - 0xdev
- (**web**) raw CSS editor surface for a card style - (e5dd1ec) - 0xdev
- (**web**) card structure editor (allowlisted slots form) - (5ba947e) - 0xdev
- (**web**) card-style API client (get/put/delete + allowlist constants) - (c8d0597) - 0xdev
- (**web**) seed theme-editor home preview from the real partial - (85e9ab3) - 0xdev
- (**web**) catalog-sourced card-style gallery picker - (c5cd2d1) - 0xdev
- (**web**) flag that the Portal live preview approximates space cards - (d1af7a8) - 0xdev
- (**web**) card animation picker (pick-by-seeing gallery) - (b14f91b) - 0xdev
- (**web**) card Source control in Presentation (auto/og/video) - (a4ad775) - 0xdev
- (**web**) expose card_source/card_animation on the space API + settings round-trip - (25f7233) - 0xdev
- (**web**) Feature card option in Presentation - (f545e83) - 0xdev
- (**web**) Chapter card option + kicker/accent/frame controls - (5d00e80) - 0xdev
- (**web**) space Portal — scope-aware landing-page editor - (71055bc) - 0xdev
- (**web**) theme workspace surfaces chrome overrides with reset - (b71af75) - 0xdev
- (**web**) component editor shows value sources with per-key reset - (a55cd84) - 0xdev
- (**web**) portal editor edits instance data, previews per theme - (dfd8c42) - 0xdev
- (**web**) Layout page shows value sources with per-field reset - (c8d6f5b) - 0xdev
- (**web**) make Components and Portal reachable again - (92d94aa) - 0xdev
- card_style prop on the homepage spaces section + editor control - (2be4dd7) - 0xdev
- validate space sections, open them to space admins, expose in contract - (ca5837b) - 0xdev
- components API exposes sources and per-key reset - (8ba08b6) - 0xdev
- component chrome resolves theme manifest defaults - (6d63a0a) - 0xdev
- layout API exposes sources and per-field reset - (f614668) - 0xdev
- builder emits per-theme resolved layout CSS - (0961ef3) - 0xdev
- layout cascade resolution (instance -> theme -> builtin) - (0b32d9e) - 0xdev
- card style inherits from the theme - (07f25a9) - 0xdev
- composable per-space card presentation - (58926f1) - 0xdev
#### Bug Fixes
- (**baitai**) gate control-plane submit to existing, in-bounds media - (893d33f) - 0xdev
- (**baitai**) bound hub I/O and the SSE relay against a hostile/slow hub - (12ba885) - 0xdev
- (**baitai**) per-API-key rate limit on the worker plane (security) - (8307343) - 0xdev
- (**baitai**) per-user in-flight job quota to bound queue flooding (security) - (baba0a5) - 0xdev
- (**baitai**) hard timeout on encode/render subprocesses (security) - (92be036) - 0xdev
- (**baitai**) validate engine + media_filename at the boundary (security) - (54d7afd) - 0xdev
- (**baitai**) image encoders report tool-missing vs not-smaller (avif skips when not beneficial) - (c0a2b29) - 0xdev
- (**baitai**) skip non-beneficial jxl variants instead of failing the job - (71fb57f) - 0xdev
- (**baitai**) preserve probe_json on move/migrate, fix canceled badge + av1 crf slider - (1ca967a) - 0xdev
- (**baitai-hub**) harden claim race, quota submits, stop error leakage - (1118130) - 0xdev
- (**changelog**) collapse duplicate sections from legacy bumps - (da2d11e) - 0xdev
- (**deps**) bump git2 0.20.4 -> 0.21.0 for RUSTSEC-2026-0183/0184 - (a27c945) - 0xdev
- (**engine**) map file:/// URIs to absolute paths on Unix - (5c7e1fe) - 0xdev
- (**engine**) route binary LSP frames through the same per-space enforcement - (c64e8a4) - 0xdev
- (**engine**) preview tiles use the theme --bg so dark themes render accurately - (d33e9a1) - 0xdev
- (**engine**) resolve the section/card catalog across the theme inheritance chain - (40e1bf8) - 0xdev
- (**engine**) write card-style files atomically - (03250d0) - 0xdev
- (**engine**) card preview inlines theme CSS instead of linking /static - (927ee0d) - 0xdev
- (**engine**) reject marker injection in card CSS + failure-safe write order - (b3a5e76) - 0xdev
- (**engine**) enforce card_source/card_animation against their catalogs - (38c9d29) - 0xdev
- (**engine**) serve preview tokens for their full TTL, not single-use - (e1e6859) - 0xdev
- (**media**) cap encoder output reads to bound runaway memory - (ac490cf) - 0xdev
- (**media**) bound image decode (pixel-bomb guard) + disable blender autoexec - (8d803a1) - 0xdev
- (**test**) update space-portal spec for the posts/masthead/hero catalog - (c161a2f) - 0xdev
- (**test**) correct hero e2e (real add-chip, post-save rebuild, populated draft check) - (0e18fff) - 0xdev
- (**theme**) scope hero carousel CSS + fix dark-theme rendering - (72833e5) - 0xdev
- (**theme**) dark-theme-safe tokens for hero badge + nav pill - (422ac42) - 0xdev
- (**theme**) pause carousel autoplay under reduced-motion; marquee tap fallback - (f4943f3) - 0xdev
- (**theme**) use a stable dark token for hero panels (dark-theme safe) - (7223107) - 0xdev
- (**theme**) drop unused ::after on animation cards; clarify fs.allow comment - (47a2d4b) - 0xdev
- (**theme**) editorial card stays editorial on hover - (67cec27) - 0xdev
- (**themes**) editorial lead uses column-gap so the feature span stays compact - (9e81c09) - 0xdev
- (**web**) portal hero preview shows skeleton on failed fetch + self-heals - (723afd0) - 0xdev
- (**web**) preview render resolves after the iframe swap - (95e5501) - 0xdev
- (**web**) escape title/bodyClass in preview doc-shell - (f98ea34) - 0xdev
- (**web**) restore space preset thumbnails; stabilize preview cache-bust - (fe6641a) - 0xdev
- (**web**) SectionsEditor re-homes layoutFields visibility + coercion tests - (160cc9a) - 0xdev
- (**web**) FieldRenderer uses ToggleSwitch for booleans (home parity) - (8426d31) - 0xdev
- (**web**) renderHeroPreview renders the hero top-bar when set - (c899073) - 0xdev
- (**web**) resolve per-space LSP permission before editor init (close enable race) - (f3ec6f3) - 0xdev
- (**web**) home hero preview solid sidebar + marquee band; enforce render test - (9894703) - 0xdev
- (**web**) point dev proxies at 127.0.0.1, not localhost - (972ad5e) - 0xdev
- (**web**) correct baitai video poster URL + scoped media paths - (a9528b5) - 0xdev
- (**web**) splitCardCss strips only the managed block it reads - (6b4f1ec) - 0xdev
- (**web**) make the card structure editor keyboard-operable - (8ca3843) - 0xdev
- (**web**) card editor data integrity on save + cross-card navigation - (e474dbf) - 0xdev
- (**web**) card editor switches to edit mode in place after first save - (b5ab117) - 0xdev
- (**web**) keep deco style-injection in lockstep with the rendered layers - (abef757) - 0xdev
- (**web**) card preview frame auto-sizes to content (no scroll overflow) - (cd3cc19) - 0xdev
- (**web**) card default-style picker is catalog-driven (drop stale enum) - (bcd7ab1) - 0xdev
- (**web**) theme-editor home preview uses the universal card contract - (cbffdd7) - 0xdev
- (**web**) component editor back target + e2e ported to the cascade contract - (4a57b33) - 0xdev
- (**web**) cap the Reading Width slider at Content Max Width - (dd10a66) - 0xdev
- (**web**) use relative asset URLs in the portal preview document - (3089455) - 0xdev
- (**web**) portal preview goes through the nonce-injecting endpoint - (6383c49) - 0xdev
- (**web**) drop the house/room metaphor from shell copy - (e922abb) - 0xdev
- harden the card-style preview surface - (a5d8ffe) - 0xdev
- server-side Portal preview rendered a non-existent template - (6de9d90) - 0xdev
- portal edits land in the store the build reads - (712551e) - 0xdev
- repair the Layout settings - (a6614ce) - 0xdev
- restore the registration settings surface - (2a6d85f) - 0xdev
#### Performance Improvements
- (**engine**) compute home post/space lists once per render - (3c83e68) - 0xdev
- (**engine**) cache the parsed template engine for live preview - (e6904a8) - 0xdev
#### Documentation
- (**baitai**) hub operator guide + clarify worker cutover flags - (39eaeeb) - 0xdev
- (**baitai**) README + JobKind doc reflect shipped video support - (9647312) - 0xdev
- (**convert**) document wire DTOs, JXL quality placeholder, and cjxl requirement - (171af8e) - 0xdev
- (**convert**) operator guide + verification notes - (84c1e08) - 0xdev
- (**engine**) correct auth-level + card-preview-test comments for middleware gating - (eb041ae) - 0xdev
- (**engine**) correct hero-preview Auth-gate rationale - (74d22b5) - 0xdev
- (**engine**) fix lsp_tickets field comment (value is LspTicket, not Instant) - (d1a93a5) - 0xdev
- (**engine**) document hero enum validation + flag home/space hero name collision - (3e03144) - 0xdev
#### Tests
- (**engine**) re-home space-RBAC unit tests onto the HTTP level - (5b3ff46) - 0xdev
- (**engine**) retarget admin RBAC regression guards at the policy table - (7583952) - 0xdev
- (**engine**) key route-coverage tests on (method, path) - (da6f9bb) - 0xdev
- (**engine**) trim unused policy imports in auth_enforcement - (f00393d) - 0xdev
- (**engine**) mark POST /auth/lsp-ticket HandlerGated (per-space write gate) - (ed42f2f) - 0xdev
- (**engine**) HTTP-level witness for GET /media private-file filter - (088f3aa) - 0xdev
- (**engine**) mark dynamic gates HandlerGated + lock behavioral coverage - (6dcf3d5) - 0xdev
- (**engine**) keep git content-read routes Auth (multi-gate, not SpaceRead) - (2caab61) - 0xdev
- (**engine**) relabel global-admin + per-space routes to true levels - (48e822c) - 0xdev
- (**engine**) extend AuthLevel with space + handler-gated levels - (c67688a) - 0xdev
- (**engine**) assert LSP rootUri is well-formed (catches \\?\ leak) - (c5e0027) - 0xdev
- (**engine**) pin LSP URI-containment symlink-escape contract - (a699f3f) - 0xdev
- (**engine**) tighten LSP ticket redemption assertion; clarify scope error - (0118bfc) - 0xdev
- (**engine**) home hero limit bounds rejected (0/101) and accepted (50) - (f3b0a3c) - 0xdev
- (**engine**) restore catalog field-name allowlist incl. hero fields - (a5ee14d) - 0xdev
- (**engine**) pin the card allowlists to their TypeScript mirror - (51ac745) - 0xdev
- (**engine**) card_source validation test follows the populated catalog - (af9bb09) - 0xdev
- (**web**) assert hero section's real props reach the fragment endpoint - (e315529) - 0xdev
- (**web**) @heavy e2e for per-space scoped editor LSP - (4c72eea) - 0xdev
- (**web**) e2e home hero workflow + draft exclusion - (05fdc24) - 0xdev
- (**web**) enable card-identity @heavy e2e; drop superseded Chapter test - (ca32b8c) - 0xdev
- (**web**) align space-portal e2e with the collapsed posts model - (033e71c) - 0xdev
- (**web**) e2e hero authoring round-trip + draft exclusion - (749eefa) - 0xdev
- (**web**) drop dead web/dist copy from the e2e fixture (frontend is embedded) - (1193a6b) - 0xdev
- (**web**) align PortalSurface tests with the collapsed posts model - (9cae57c) - 0xdev
- (**web**) e2e for the baitai admin queue (render, diagnostics, retry round-trip) - (154861d) - 0xdev
- (**web**) cover grain-only and hidden-grain edges for domDecoLayers - (3e02d24) - 0xdev
- (**web**) e2e — author a Chapter-like card, see it in the catalog, persist - (5612b96) - 0xdev
- (**web**) retarget the card-identity e2e specs to the universal partial - (68d90fb) - 0xdev
- (**web**) card-identity animation source e2e - (22be279) - 0xdev
- (**web**) card-identity source axis e2e (og overrides cover) - (0891513) - 0xdev
- (**web**) card-identity floor e2e (feature card + per-space og:card) - (b0289d9) - 0xdev
- (**web**) chapter + editorial card-pattern vitest + e2e - (871051b) - 0xdev
- (**web**) space Portal e2e — full edit/save/persist loop - (eafeac9) - 0xdev
#### Build system
- move cargo profiles to workspace root + slim dev debuginfo - (2e935b1) - 0xdev
#### Refactoring
- (**baitai**) move admin contract DTOs to the shared baitai-types crate - (9696816) - 0xdev
- (**baitai**) rename convert subsystem to baitai (crates, queue, contract, routes, scope) - (379f79d) - 0xdev
- (**engine**) drop redundant in-handler admin gates in media/baitai admin - (6f767fb) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin content mgmt - (087d009) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin security/users - (7ef4e63) - 0xdev
- (**engine**) drop redundant in-handler admin gates in lib/components/portal - (dcac9dc) - 0xdev
- (**engine**) drop redundant in-handler admin gates in content/settings core - (b6f7061) - 0xdev
- (**engine**) drop redundant in-handler admin gates in themes (middleware enforces) - (b949c3c) - 0xdev
- (**engine**) drop redundant in-handler space gates (middleware enforces) - (79f5ec8) - 0xdev
- (**engine**) dedup LSP rootUri via shared path_to_file_uri; reject file:// authority - (d28690c) - 0xdev
- (**engine**) render hero from FeaturedItem; resolve_hero by key - (f73711a) - 0xdev
- (**engine**) HeroMode::as_str() replaces Debug-format at 4 sites - (8fb6a82) - 0xdev
- (**engine**) retire the unused layout_*.html partials and their CSS - (c16a1ab) - 0xdev
- (**engine**) retire the bespoke section_post_*.html partials - (17e1aad) - 0xdev
- (**engine**) rename validate_card_key → validate_style_key - (42c4fe3) - 0xdev
- (**engine**) delete the render-dead cover_display / card_custom plumbing - (5db519d) - 0xdev
- (**engine**) render the directory pages through the universal CardSpec partial - (8d70765) - 0xdev
- (**engine**) render the minimal card via the universal CardSpec partial - (45b71e7) - 0xdev
- (**engine**) render the dominant card via the universal CardSpec partial - (211c5de) - 0xdev
- (**engine**) render the gallery card via the universal CardSpec partial - (1bdb866) - 0xdev
- (**engine**) render the chapter card via the universal CardSpec partial - (8de948a) - 0xdev
- (**theme**) delete the dead bespoke card CSS superseded by the partial - (c20ae0c) - 0xdev
- (**web**) localize shared UI primitive defaults and labels - (2e16057) - 0xdev
- (**web**) localize shared UI primitives - (e44325b) - 0xdev
- (**web**) localize editor blocks and shared modals/galleries - (3b4006f) - 0xdev
- (**web**) localize the admin pages - (46ab86f) - 0xdev
- (**web**) SectionsEditor renders through usePreviewFrame - (756b54d) - 0xdev
- (**web**) localize the kanri admin shell - (0f8d756) - 0xdev
- (**web**) localize settings, theme, and component-editor panels - (d83de2f) - 0xdev
- (**web**) FixturePreview renders through usePreviewFrame - (aeccf70) - 0xdev
- (**web**) localize content, library, and card-editor components - (b929da6) - 0xdev
- (**web**) localize the content filter bar - (1803871) - 0xdev
- (**web**) HomeSectionsPage delegates sections to SectionsEditor - (e4bfa7a) - 0xdev
- (**web**) PortalSurface delegates to SectionsEditor - (b1837c7) - 0xdev
- (**web**) extract useStyleEditor from the card + section editors - (6820b16) - 0xdev
- (**web**) effects panel reuses SegmentedControl + stable target - (e4372d9) - 0xdev
- (**web**) card editor on UiEditor panel rail (Structure/Style/Effects) - (4af97c7) - 0xdev
- (**web**) card structure editor uses OptionSelect + icon buttons - (dbd286b) - 0xdev
- (**web**) drop Components from the global nav rail - (872adb1) - 0xdev
- (**web**) Presentation keeps card identity; Portal owns page layout - (1a38096) - 0xdev
- dissolve render-dead per-space card-style columns - (eef62d6) - 0xdev
#### Miscellaneous Chores
- (**deps**) swap cookie-chain exemptions for trusted audits - (89735f9) - 0xdev
- (**deps**) vet-exempt the ureq-3 cookie chain - (78e5c71) - 0xdev
- (**supply-chain**) certify wait-timeout 0.2.1 safe-to-deploy - (9f1ea47) - 0xdev
- (**version**) 1.0.0-rc.12 - (98d11e4) - 0xdev
- (**web**) bump vite to 7.3.5 + force js-yaml >=4.2.0 (security) - (b27912c) - 0xdev
- clear feature-card-removal leftovers - (639ebbf) - 0xdev
- drop the stale tracked engine/themes/default artifact - (2d4804f) - 0xdev
#### Style
- (**web**) card-style tiles use admin tokens (dark mode) - (a9ada58) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.11 - (369e61c) - 0xdev
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## 1.0.0-rc.12 - 2026-06-21
#### Features
- (**api**) /api/v1/convert worker contract with scoped-token auth - (88de90c) - 0xdev
- (**api**) convert-scoped tokens cannot authenticate user routes - (66bc576) - 0xdev
- (**baitai**) relay the hub admin SSE into Sakka's event channel - (2f67947) - 0xdev
- (**baitai**) proxy the admin queue to the hub (list/retry/cancel) - (719a766) - 0xdev
- (**baitai**) hub admin queue carries params, error_log, encoder_online - (c253b81) - 0xdev
- (**baitai**) align hub worker routes so one worker serves both modes - (101b6a4) - 0xdev
- (**baitai**) submit cutover to the hub (opt-in, absolute caps) - (02ee2e4) - 0xdev
- (**baitai**) Sakka->hub submit client (verified against the live hub) - (c91de3a) - 0xdev
- (**baitai**) route every enqueue site through the submit cap authority - (07f17a3) - 0xdev
- (**baitai**) cap authority on the submit side; next_job relays refs - (866acc0) - 0xdev
- (**baitai**) persist submit-time capability refs on baitai_jobs - (ef5785d) - 0xdev
- (**baitai**) byte plane via capability URLs (claim-time minted, worker uses outputs) - (01f9991) - 0xdev
- (**baitai**) unauthenticated capability media endpoints (GET/PUT /media-cap) - (afa9535) - 0xdev
- (**baitai**) media_cap HMAC capability token (read/write, path-scoped, expiring) - (78def43) - 0xdev
- (**baitai**) CLI to mint baitai submit/worker API keys - (8b05d59) - 0xdev
- (**baitai**) authenticated control-plane submit + status API - (4b5e446) - 0xdev
- (**baitai**) control-plane submit/status DTOs in baitai-types - (3c1ca5c) - 0xdev
- (**baitai**) baitai's own API-key store (submit/worker roles) - (e08cf2f) - 0xdev
- (**baitai**) serve AV1/normalized variants for space-card cover videos - (49d3d1f) - 0xdev
- (**baitai**) push live admin-queue updates over SSE - (6507785) - 0xdev
- (**baitai**) serve AV1/normalized MP4 variants for content videos - (e961a17) - 0xdev
- (**baitai**) multi-output jobs + dual MP4/AV1 production - (e4ef60d) - 0xdev
- (**baitai**) cancel a pending/processing job (soft cancel) - (a01a78c) - 0xdev
- (**baitai**) ffprobe source specs on video upload + show in the queue - (f21e8df) - 0xdev
- (**baitai**) video transcoding settings UI + codec-aware CRF clamp - (be5fb26) - 0xdev
- (**baitai**) admin Blender render-submit endpoint - (900f68e) - 0xdev
- (**baitai**) wire Blender through worker + worker-plane handler - (ea86b2a) - 0xdev
- (**baitai**) claim_next filters by worker-advertised kinds - (4ee9a6a) - 0xdev
- (**baitai**) blender render tool (wraps blender -b) - (b5bcb8d) - 0xdev
- (**baitai**) Blender job kind + BlenderParams in the contract - (95f7d4f) - 0xdev
- (**baitai**) admin DTO exposes params, output path, per-attempt error_log - (5c9c386) - 0xdev
- (**baitai**) capture encoder stderr + exit + stage on failure - (a8acd4f) - 0xdev
- (**baitai**) per-attempt error_log on jobs (mark_failed_detailed) - (681f743) - 0xdev
- (**baitai**) instance-admin queue endpoint (list jobs + encoder-online + retry) - (8b28632) - 0xdev
- (**baitai**) DB retry + encoder-online probe for the admin queue - (50979aa) - 0xdev
- (**baitai**) transcode + store video variants end-to-end (worker + contract) - (cf95566) - 0xdev
- (**baitai**) carry VideoParams in the job contract - (db63c45) - 0xdev
- (**baitai**) add params_json to baitai_jobs for video settings snapshot - (3856725) - 0xdev
- (**baitai-hub**) worker + admin planes, binary + key CLI - (e28b45e) - 0xdev
- (**baitai-hub**) control plane + key-auth foundation - (93576e9) - 0xdev
- (**baitai-hub**) the hub's job queue (enqueue/claim/report/admin ops) - (364529d) - 0xdev
- (**baitai-hub**) new standalone hub crate — db foundation + key store - (0bcba98) - 0xdev
- (**content**) themes ship component-chrome defaults in the manifest - (bc0396f) - 0xdev
- (**content**) themes ship layout posture defaults in the manifest - (29282f6) - 0xdev
- (**convert**) worker poll loop + image encode + HTTP client - (de367d5) - 0xdev
- (**convert**) sakka-convert worker CLI skeleton - (8f66da9) - 0xdev
- (**convert**) add sakka-convert-types control-plane contract crate - (522df66) - 0xdev
- (**db**) add api_tokens.scope; gate non-user scopes to admins - (e0df3ae) - 0xdev
- (**db**) convert_jobs queue ops — atomic claim, lease, retry - (f770b76) - 0xdev
- (**db**) add convert_jobs queue table (sqlite + pg) - (cde785c) - 0xdev
- (**db**) per-space card_label + accent_color columns - (7ffc42b) - 0xdev
- (**db**) portal data moves to instance settings - (75b90ae) - 0xdev
- (**db**) layout overrides become explicit (presence = overridden) - (65e4eea) - 0xdev
- (**engine**) enforce ROUTE_POLICIES in middleware (double-gated) - (b27489c) - 0xdev
- (**engine**) promote route-auth policy table to a runtime module - (c952892) - 0xdev
- (**engine**) hero-preview fragment endpoint (real partial, sample items) - (b650cb4) - 0xdev
- (**engine**) confine tinymist to the per-space root (spawn seam + rewrite + URI clamp) - (c3f0e3a) - 0xdev
- (**engine**) pure helpers to confine LSP doc URIs and force initialize root - (0dd7b41) - 0xdev
- (**engine**) redeem LSP ticket into a per-space scope and resolve its root - (d579101) - 0xdev
- (**engine**) bind LSP ticket to a space, gate on per-space write role - (4c333b5) - 0xdev
- (**engine**) home hero section type + validation (catalog hero on the home) - (7f49745) - 0xdev
- (**engine**) render the catalog hero on the home; retire the splash partial - (4852183) - 0xdev
- (**engine**) visibility-safe home_hero_feed (spaces + cross-blog recent) - (2e0b0fb) - 0xdev
- (**engine**) FeaturedItem projection for posts and spaces - (8aaba37) - 0xdev
- (**engine**) hero section-type def + select field control - (a2e18e9) - 0xdev
- (**engine**) hero catalog API endpoints - (da77ef6) - 0xdev
- (**engine**) hero style + decorator preview renderers - (dad6498) - 0xdev
- (**engine**) resolve hero sections into view models - (e7d1b9b) - 0xdev
- (**engine**) hero + decorator catalog resolution - (07c4bc9) - 0xdev
- (**engine**) validate hero section enum props - (5ec0284) - 0xdev
- (**engine**) register hero section type + post demand - (75d91af) - 0xdev
- (**engine**) add HeroSpec/HeroDecoratorSpec manifest catalogs - (109bb15) - 0xdev
- (**engine**) collapse post sections into a posts type + section_style - (8dbf7fc) - 0xdev
- (**engine**) render post-sections through the section-style catalog - (0155467) - 0xdev
- (**engine**) section-style catalog GET + tile-preview routes - (f5ba01c) - 0xdev
- (**engine**) GET/PUT/DELETE /api/themes/{name}/sections/{key} + POST section-preview - (e6f436f) - 0xdev
- (**engine**) section preview render fns + generalize wrap_preview_page - (9492408) - 0xdev
- (**engine**) post-section style model + generic partial + editorial built-in - (55c83b0) - 0xdev
- (**engine**) ad-hoc card preview endpoint for live editing - (ba4df0d) - 0xdev
- (**engine**) PUT/DELETE card-style write surface - (d6d925e) - 0xdev
- (**engine**) GET a card style's structure + CSS for the editor - (92f3e9a) - 0xdev
- (**engine**) CardSpec->TOML block serializer + card CSS reader - (bae3ce0) - 0xdev
- (**engine**) marker-block surgery for CMS-managed card styles - (5358ce8) - 0xdev
- (**engine**) home-spaces preview fragment from the real partial - (811f2fe) - 0xdev
- (**engine**) make the home grid + directories catalog-driven - (b15f931) - 0xdev
- (**engine**) live card-style preview endpoint for the picker - (6e61bde) - 0xdev
- (**engine**) catalog-styles API for the card-style picker - (c218be3) - 0xdev
- (**engine**) complete the goo — a custom card_style with the gooey title - (446beb0) - 0xdev
- (**engine**) cover-less spaces render a live theme-nameplate (og PNG opt-in) - (c295404) - 0xdev
- (**engine**) card body slot tags its face + a card_label slot source - (62383dc) - 0xdev
- (**engine**) named CardSpec catalog ([cards.*]) threaded into the home context - (5c271f9) - 0xdev
- (**engine**) card.html renders a body slot from the face + slot effects - (a50f210) - 0xdev
- (**engine**) extend CardSpec — body region, visual source, slot effects - (ffed2bd) - 0xdev
- (**engine**) render the space grid in one uniform card_style - (ed1ed10) - 0xdev
- (**engine**) CARD_STYLES catalog + resolve_presentation (the card face) - (ace249a) - 0xdev
- (**engine**) curated card animation catalog (drift/aurora/shimmer/mesh) - (b5bea42) - 0xdev
- (**engine**) resolve card_visual onto the space card view-model - (0597f46) - 0xdev
- (**engine**) card_source fields + resolve_card_visual - (0fb9b8d) - 0xdev
- (**engine**) card_source + card_animation columns on spaces - (dc51c12) - 0xdev
- (**engine**) feature cover-display mode - (e17c8a5) - 0xdev
- (**engine**) per-space og:card identity image at build time - (40913ac) - 0xdev
- (**engine**) post_editorial section type + catalog entry - (5e77d81) - 0xdev
- (**engine**) expose card_label + accent_color on SpaceView - (ce0821e) - 0xdev
- (**engine**) frame axis + chapter cover_display preset expansion - (1b8ef97) - 0xdev
- (**engine**) accept + validate per-space card_label and accent_color - (1632564) - 0xdev
- (**engine**) thread card_label + accent_color into SpaceConfig - (516227b) - 0xdev
- (**media**) enqueue video transcode jobs on upload + video.* settings - (3fb4ed7) - 0xdev
- (**media**) ffmpeg video transcode (normalize/optimize/AV1/cap) + variant paths - (19baa69) - 0xdev
- (**media**) keep WebP inline, enqueue AVIF/JXL to the convert queue - (f35c81f) - 0xdev
- (**theme**) rune decorator + focus/carousel hero styles - (97c4026) - 0xdev
- (**theme**) generic hero partial + space_index branch + subnav - (24615a4) - 0xdev
- (**theme**) wrap built-in card styles in editor markers - (4515cf2) - 0xdev
- (**theme**) curated card animation effects (drift/aurora/shimmer/mesh) - (55add88) - 0xdev
- (**theme**) feature card renders by visual kind (cover/video/og) - (8b7ac94) - 0xdev
- (**theme**) feature card styles - (379739a) - 0xdev
- (**theme**) feature card branch + per-space og:image meta - (a5a2e97) - 0xdev
- (**theme**) editorial post-section styles - (1b63fe9) - 0xdev
- (**theme**) editorial post-section partial + dispatch - (5ddf17f) - 0xdev
- (**theme**) chapter card styles (panel, plaque, kicker, accent hover) - (95894a5) - 0xdev
- (**theme**) chapter/panel branch in the spaces grid - (9b017df) - 0xdev
- (**themes**) port editorial/terminal/codex section skins to the generic contract - (a6ee922) - 0xdev
- (**web**) portal hero preview via real-partial fragment; drop renderHeroPreview mirror - (be26fe8) - 0xdev
- (**web**) usePreviewFrame — shared preview doc-shell + iframe flow - (6441ff7) - 0xdev
- (**web**) compile-check i18n message keys - (0a982af) - 0xdev
- (**web**) scope-aware SectionsEditor (shared section list + preview) - (6529c4c) - 0xdev
- (**web**) FieldRenderer (one field-type to control mapping) - (aaa0ea6) - 0xdev
- (**web**) shared renderHeroPreview (one hero client-preview render) - (18518dc) - 0xdev
- (**web**) scope editor LSP to the post's space and enable it for per-space writers - (354776d) - 0xdev
- (**web**) first-class home hero editor (galleries, source dropdown, catalog preview) - (7090a5a) - 0xdev
- (**web**) home hero source labels; accept spaces source on the space hero - (d5bc3e5) - 0xdev
- (**web**) hero authoring row + preview in PortalSurface - (80245db) - 0xdev
- (**web**) hero style + decorator galleries - (eac10e0) - 0xdev
- (**web**) generic per-kind param chips + Blender in the queue - (fa31831) - 0xdev
- (**web**) cache-bust the portal preview's theme assets - (af206be) - 0xdev
- (**web**) section_style picker in the space portal editor - (e35aa3c) - 0xdev
- (**web**) live client-side updates + preview for the baitai queue - (cd2b531) - 0xdev
- (**web**) baitai admin queue page (table + dockable detail + retry) - (aa221a5) - 0xdev
- (**web**) section-style editor page + style library - (6ce7d4c) - 0xdev
- (**web**) parameterize the card editing pieces to serve section authoring - (05f392d) - 0xdev
- (**web**) live preview in the card editor - (2cb7e04) - 0xdev
- (**web**) wire the card editor's four panels + constrain the preview - (e933444) - 0xdev
- (**web**) card Effects — pick-and-see gallery applied per zone - (09f28cf) - 0xdev
- (**web**) card Style editor on CodeMirror - (581f308) - 0xdev
- (**web**) card Size panel — aspect-ratio + density presets - (00ee647) - 0xdev
- (**web**) card Structure as a visual zone stack - (f56d238) - 0xdev
- (**web**) plain-language card vocabulary + SegmentedControl - (1cb92ed) - 0xdev
- (**web**) card style library in Components → Cards (tiles + new/duplicate) - (a272e20) - 0xdev
- (**web**) card editor page (structure + CSS + preview + save) - (37f1285) - 0xdev
- (**web**) raw CSS editor surface for a card style - (e5dd1ec) - 0xdev
- (**web**) card structure editor (allowlisted slots form) - (5ba947e) - 0xdev
- (**web**) card-style API client (get/put/delete + allowlist constants) - (c8d0597) - 0xdev
- (**web**) seed theme-editor home preview from the real partial - (85e9ab3) - 0xdev
- (**web**) catalog-sourced card-style gallery picker - (c5cd2d1) - 0xdev
- (**web**) flag that the Portal live preview approximates space cards - (d1af7a8) - 0xdev
- (**web**) card animation picker (pick-by-seeing gallery) - (b14f91b) - 0xdev
- (**web**) card Source control in Presentation (auto/og/video) - (a4ad775) - 0xdev
- (**web**) expose card_source/card_animation on the space API + settings round-trip - (25f7233) - 0xdev
- (**web**) Feature card option in Presentation - (f545e83) - 0xdev
- (**web**) Chapter card option + kicker/accent/frame controls - (5d00e80) - 0xdev
- (**web**) space Portal — scope-aware landing-page editor - (71055bc) - 0xdev
- (**web**) theme workspace surfaces chrome overrides with reset - (b71af75) - 0xdev
- (**web**) component editor shows value sources with per-key reset - (a55cd84) - 0xdev
- (**web**) portal editor edits instance data, previews per theme - (dfd8c42) - 0xdev
- (**web**) Layout page shows value sources with per-field reset - (c8d6f5b) - 0xdev
- (**web**) make Components and Portal reachable again - (92d94aa) - 0xdev
- card_style prop on the homepage spaces section + editor control - (2be4dd7) - 0xdev
- validate space sections, open them to space admins, expose in contract - (ca5837b) - 0xdev
- components API exposes sources and per-key reset - (8ba08b6) - 0xdev
- component chrome resolves theme manifest defaults - (6d63a0a) - 0xdev
- layout API exposes sources and per-field reset - (f614668) - 0xdev
- builder emits per-theme resolved layout CSS - (0961ef3) - 0xdev
- layout cascade resolution (instance -> theme -> builtin) - (0b32d9e) - 0xdev
- card style inherits from the theme - (07f25a9) - 0xdev
- composable per-space card presentation - (58926f1) - 0xdev
#### Bug Fixes
- (**baitai**) gate control-plane submit to existing, in-bounds media - (893d33f) - 0xdev
- (**baitai**) bound hub I/O and the SSE relay against a hostile/slow hub - (12ba885) - 0xdev
- (**baitai**) per-API-key rate limit on the worker plane (security) - (8307343) - 0xdev
- (**baitai**) per-user in-flight job quota to bound queue flooding (security) - (baba0a5) - 0xdev
- (**baitai**) hard timeout on encode/render subprocesses (security) - (92be036) - 0xdev
- (**baitai**) validate engine + media_filename at the boundary (security) - (54d7afd) - 0xdev
- (**baitai**) image encoders report tool-missing vs not-smaller (avif skips when not beneficial) - (c0a2b29) - 0xdev
- (**baitai**) skip non-beneficial jxl variants instead of failing the job - (71fb57f) - 0xdev
- (**baitai**) preserve probe_json on move/migrate, fix canceled badge + av1 crf slider - (1ca967a) - 0xdev
- (**baitai-hub**) harden claim race, quota submits, stop error leakage - (1118130) - 0xdev
- (**changelog**) collapse duplicate sections from legacy bumps - (da2d11e) - 0xdev
- (**deps**) bump git2 0.20.4 -> 0.21.0 for RUSTSEC-2026-0183/0184 - (a27c945) - 0xdev
- (**engine**) map file:/// URIs to absolute paths on Unix - (5c7e1fe) - 0xdev
- (**engine**) route binary LSP frames through the same per-space enforcement - (c64e8a4) - 0xdev
- (**engine**) preview tiles use the theme --bg so dark themes render accurately - (d33e9a1) - 0xdev
- (**engine**) resolve the section/card catalog across the theme inheritance chain - (40e1bf8) - 0xdev
- (**engine**) write card-style files atomically - (03250d0) - 0xdev
- (**engine**) card preview inlines theme CSS instead of linking /static - (927ee0d) - 0xdev
- (**engine**) reject marker injection in card CSS + failure-safe write order - (b3a5e76) - 0xdev
- (**engine**) enforce card_source/card_animation against their catalogs - (38c9d29) - 0xdev
- (**engine**) serve preview tokens for their full TTL, not single-use - (e1e6859) - 0xdev
- (**media**) cap encoder output reads to bound runaway memory - (ac490cf) - 0xdev
- (**media**) bound image decode (pixel-bomb guard) + disable blender autoexec - (8d803a1) - 0xdev
- (**test**) update space-portal spec for the posts/masthead/hero catalog - (c161a2f) - 0xdev
- (**test**) correct hero e2e (real add-chip, post-save rebuild, populated draft check) - (0e18fff) - 0xdev
- (**theme**) scope hero carousel CSS + fix dark-theme rendering - (72833e5) - 0xdev
- (**theme**) dark-theme-safe tokens for hero badge + nav pill - (422ac42) - 0xdev
- (**theme**) pause carousel autoplay under reduced-motion; marquee tap fallback - (f4943f3) - 0xdev
- (**theme**) use a stable dark token for hero panels (dark-theme safe) - (7223107) - 0xdev
- (**theme**) drop unused ::after on animation cards; clarify fs.allow comment - (47a2d4b) - 0xdev
- (**theme**) editorial card stays editorial on hover - (67cec27) - 0xdev
- (**themes**) editorial lead uses column-gap so the feature span stays compact - (9e81c09) - 0xdev
- (**web**) portal hero preview shows skeleton on failed fetch + self-heals - (723afd0) - 0xdev
- (**web**) preview render resolves after the iframe swap - (95e5501) - 0xdev
- (**web**) escape title/bodyClass in preview doc-shell - (f98ea34) - 0xdev
- (**web**) restore space preset thumbnails; stabilize preview cache-bust - (fe6641a) - 0xdev
- (**web**) SectionsEditor re-homes layoutFields visibility + coercion tests - (160cc9a) - 0xdev
- (**web**) FieldRenderer uses ToggleSwitch for booleans (home parity) - (8426d31) - 0xdev
- (**web**) renderHeroPreview renders the hero top-bar when set - (c899073) - 0xdev
- (**web**) resolve per-space LSP permission before editor init (close enable race) - (f3ec6f3) - 0xdev
- (**web**) home hero preview solid sidebar + marquee band; enforce render test - (9894703) - 0xdev
- (**web**) point dev proxies at 127.0.0.1, not localhost - (972ad5e) - 0xdev
- (**web**) correct baitai video poster URL + scoped media paths - (a9528b5) - 0xdev
- (**web**) splitCardCss strips only the managed block it reads - (6b4f1ec) - 0xdev
- (**web**) make the card structure editor keyboard-operable - (8ca3843) - 0xdev
- (**web**) card editor data integrity on save + cross-card navigation - (e474dbf) - 0xdev
- (**web**) card editor switches to edit mode in place after first save - (b5ab117) - 0xdev
- (**web**) keep deco style-injection in lockstep with the rendered layers - (abef757) - 0xdev
- (**web**) card preview frame auto-sizes to content (no scroll overflow) - (cd3cc19) - 0xdev
- (**web**) card default-style picker is catalog-driven (drop stale enum) - (bcd7ab1) - 0xdev
- (**web**) theme-editor home preview uses the universal card contract - (cbffdd7) - 0xdev
- (**web**) component editor back target + e2e ported to the cascade contract - (4a57b33) - 0xdev
- (**web**) cap the Reading Width slider at Content Max Width - (dd10a66) - 0xdev
- (**web**) use relative asset URLs in the portal preview document - (3089455) - 0xdev
- (**web**) portal preview goes through the nonce-injecting endpoint - (6383c49) - 0xdev
- (**web**) drop the house/room metaphor from shell copy - (e922abb) - 0xdev
- harden the card-style preview surface - (a5d8ffe) - 0xdev
- server-side Portal preview rendered a non-existent template - (6de9d90) - 0xdev
- portal edits land in the store the build reads - (712551e) - 0xdev
- repair the Layout settings - (a6614ce) - 0xdev
- restore the registration settings surface - (2a6d85f) - 0xdev
#### Performance Improvements
- (**engine**) compute home post/space lists once per render - (3c83e68) - 0xdev
- (**engine**) cache the parsed template engine for live preview - (e6904a8) - 0xdev
#### Documentation
- (**baitai**) hub operator guide + clarify worker cutover flags - (39eaeeb) - 0xdev
- (**baitai**) README + JobKind doc reflect shipped video support - (9647312) - 0xdev
- (**convert**) document wire DTOs, JXL quality placeholder, and cjxl requirement - (171af8e) - 0xdev
- (**convert**) operator guide + verification notes - (84c1e08) - 0xdev
- (**engine**) correct auth-level + card-preview-test comments for middleware gating - (eb041ae) - 0xdev
- (**engine**) correct hero-preview Auth-gate rationale - (74d22b5) - 0xdev
- (**engine**) fix lsp_tickets field comment (value is LspTicket, not Instant) - (d1a93a5) - 0xdev
- (**engine**) document hero enum validation + flag home/space hero name collision - (3e03144) - 0xdev
#### Tests
- (**engine**) re-home space-RBAC unit tests onto the HTTP level - (5b3ff46) - 0xdev
- (**engine**) retarget admin RBAC regression guards at the policy table - (7583952) - 0xdev
- (**engine**) key route-coverage tests on (method, path) - (da6f9bb) - 0xdev
- (**engine**) trim unused policy imports in auth_enforcement - (f00393d) - 0xdev
- (**engine**) mark POST /auth/lsp-ticket HandlerGated (per-space write gate) - (ed42f2f) - 0xdev
- (**engine**) HTTP-level witness for GET /media private-file filter - (088f3aa) - 0xdev
- (**engine**) mark dynamic gates HandlerGated + lock behavioral coverage - (6dcf3d5) - 0xdev
- (**engine**) keep git content-read routes Auth (multi-gate, not SpaceRead) - (2caab61) - 0xdev
- (**engine**) relabel global-admin + per-space routes to true levels - (48e822c) - 0xdev
- (**engine**) extend AuthLevel with space + handler-gated levels - (c67688a) - 0xdev
- (**engine**) assert LSP rootUri is well-formed (catches \\?\ leak) - (c5e0027) - 0xdev
- (**engine**) pin LSP URI-containment symlink-escape contract - (a699f3f) - 0xdev
- (**engine**) tighten LSP ticket redemption assertion; clarify scope error - (0118bfc) - 0xdev
- (**engine**) home hero limit bounds rejected (0/101) and accepted (50) - (f3b0a3c) - 0xdev
- (**engine**) restore catalog field-name allowlist incl. hero fields - (a5ee14d) - 0xdev
- (**engine**) pin the card allowlists to their TypeScript mirror - (51ac745) - 0xdev
- (**engine**) card_source validation test follows the populated catalog - (af9bb09) - 0xdev
- (**web**) assert hero section's real props reach the fragment endpoint - (e315529) - 0xdev
- (**web**) @heavy e2e for per-space scoped editor LSP - (4c72eea) - 0xdev
- (**web**) e2e home hero workflow + draft exclusion - (05fdc24) - 0xdev
- (**web**) enable card-identity @heavy e2e; drop superseded Chapter test - (ca32b8c) - 0xdev
- (**web**) align space-portal e2e with the collapsed posts model - (033e71c) - 0xdev
- (**web**) e2e hero authoring round-trip + draft exclusion - (749eefa) - 0xdev
- (**web**) drop dead web/dist copy from the e2e fixture (frontend is embedded) - (1193a6b) - 0xdev
- (**web**) align PortalSurface tests with the collapsed posts model - (9cae57c) - 0xdev
- (**web**) e2e for the baitai admin queue (render, diagnostics, retry round-trip) - (154861d) - 0xdev
- (**web**) cover grain-only and hidden-grain edges for domDecoLayers - (3e02d24) - 0xdev
- (**web**) e2e — author a Chapter-like card, see it in the catalog, persist - (5612b96) - 0xdev
- (**web**) retarget the card-identity e2e specs to the universal partial - (68d90fb) - 0xdev
- (**web**) card-identity animation source e2e - (22be279) - 0xdev
- (**web**) card-identity source axis e2e (og overrides cover) - (0891513) - 0xdev
- (**web**) card-identity floor e2e (feature card + per-space og:card) - (b0289d9) - 0xdev
- (**web**) chapter + editorial card-pattern vitest + e2e - (871051b) - 0xdev
- (**web**) space Portal e2e — full edit/save/persist loop - (eafeac9) - 0xdev
#### Build system
- move cargo profiles to workspace root + slim dev debuginfo - (2e935b1) - 0xdev
#### Refactoring
- (**baitai**) move admin contract DTOs to the shared baitai-types crate - (9696816) - 0xdev
- (**baitai**) rename convert subsystem to baitai (crates, queue, contract, routes, scope) - (379f79d) - 0xdev
- (**engine**) drop redundant in-handler admin gates in media/baitai admin - (6f767fb) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin content mgmt - (087d009) - 0xdev
- (**engine**) drop redundant in-handler admin gates in admin security/users - (7ef4e63) - 0xdev
- (**engine**) drop redundant in-handler admin gates in lib/components/portal - (dcac9dc) - 0xdev
- (**engine**) drop redundant in-handler admin gates in content/settings core - (b6f7061) - 0xdev
- (**engine**) drop redundant in-handler admin gates in themes (middleware enforces) - (b949c3c) - 0xdev
- (**engine**) drop redundant in-handler space gates (middleware enforces) - (79f5ec8) - 0xdev
- (**engine**) dedup LSP rootUri via shared path_to_file_uri; reject file:// authority - (d28690c) - 0xdev
- (**engine**) render hero from FeaturedItem; resolve_hero by key - (f73711a) - 0xdev
- (**engine**) HeroMode::as_str() replaces Debug-format at 4 sites - (8fb6a82) - 0xdev
- (**engine**) retire the unused layout_*.html partials and their CSS - (c16a1ab) - 0xdev
- (**engine**) retire the bespoke section_post_*.html partials - (17e1aad) - 0xdev
- (**engine**) rename validate_card_key → validate_style_key - (42c4fe3) - 0xdev
- (**engine**) delete the render-dead cover_display / card_custom plumbing - (5db519d) - 0xdev
- (**engine**) render the directory pages through the universal CardSpec partial - (8d70765) - 0xdev
- (**engine**) render the minimal card via the universal CardSpec partial - (45b71e7) - 0xdev
- (**engine**) render the dominant card via the universal CardSpec partial - (211c5de) - 0xdev
- (**engine**) render the gallery card via the universal CardSpec partial - (1bdb866) - 0xdev
- (**engine**) render the chapter card via the universal CardSpec partial - (8de948a) - 0xdev
- (**theme**) delete the dead bespoke card CSS superseded by the partial - (c20ae0c) - 0xdev
- (**web**) localize shared UI primitive defaults and labels - (2e16057) - 0xdev
- (**web**) localize shared UI primitives - (e44325b) - 0xdev
- (**web**) localize editor blocks and shared modals/galleries - (3b4006f) - 0xdev
- (**web**) localize the admin pages - (46ab86f) - 0xdev
- (**web**) SectionsEditor renders through usePreviewFrame - (756b54d) - 0xdev
- (**web**) localize the kanri admin shell - (0f8d756) - 0xdev
- (**web**) localize settings, theme, and component-editor panels - (d83de2f) - 0xdev
- (**web**) FixturePreview renders through usePreviewFrame - (aeccf70) - 0xdev
- (**web**) localize content, library, and card-editor components - (b929da6) - 0xdev
- (**web**) localize the content filter bar - (1803871) - 0xdev
- (**web**) HomeSectionsPage delegates sections to SectionsEditor - (e4bfa7a) - 0xdev
- (**web**) PortalSurface delegates to SectionsEditor - (b1837c7) - 0xdev
- (**web**) extract useStyleEditor from the card + section editors - (6820b16) - 0xdev
- (**web**) effects panel reuses SegmentedControl + stable target - (e4372d9) - 0xdev
- (**web**) card editor on UiEditor panel rail (Structure/Style/Effects) - (4af97c7) - 0xdev
- (**web**) card structure editor uses OptionSelect + icon buttons - (dbd286b) - 0xdev
- (**web**) drop Components from the global nav rail - (872adb1) - 0xdev
- (**web**) Presentation keeps card identity; Portal owns page layout - (1a38096) - 0xdev
- dissolve render-dead per-space card-style columns - (eef62d6) - 0xdev
#### Miscellaneous Chores
- (**deps**) swap cookie-chain exemptions for trusted audits - (89735f9) - 0xdev
- (**deps**) vet-exempt the ureq-3 cookie chain - (78e5c71) - 0xdev
- (**supply-chain**) certify wait-timeout 0.2.1 safe-to-deploy - (9f1ea47) - 0xdev
- (**web**) bump vite to 7.3.5 + force js-yaml >=4.2.0 (security) - (b27912c) - 0xdev
- clear feature-card-removal leftovers - (639ebbf) - 0xdev
- drop the stale tracked engine/themes/default artifact - (2d4804f) - 0xdev
#### Style
- (**web**) card-style tiles use admin tokens (dark mode) - (a9ada58) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.11 - (369e61c) - 0xdev
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## 1.0.0-rc.11 - 2026-06-10
#### Features
- (**engine**) JSON Schema emitter for API response contracts - (cee3d07) - 0xdev
- (**engine**) derive JsonSchema on API response types - (42d388d) - 0xdev
- (**web**) validate API responses with generated TypeBox contracts - (b4624f7) - 0xdev
- (**web**) generate TypeBox API contracts from engine schemas - (b73a310) - 0xdev
#### Bug Fixes
- (**effects**) comply with noUncheckedIndexedAccess - (76a6c88) - 0xdev
- (**scripts**) make `just test web` immune to the POSIX shell arg-drop - (c2094c7) - 0xdev
- (**scripts**) make the contract staleness gate actually bite - (49bab2a) - 0xdev
- (**web**) keep settings dirty-tracking reactive; review follow-ups - (064486e) - 0xdev
- (**web**) comply with noUncheckedIndexedAccess across the app - (5c92ae6) - 0xdev
#### Documentation
- (**web**) state the contract gate's guarantee boundary precisely - (594e6ce) - 0xdev
#### Tests
- (**web**) restore three required-field drift assertions - (9c88564) - 0xdev
#### Build system
- (**web**) gate the build on the app-wide typecheck - (e87b2cb) - 0xdev
#### Continuous Integration
- fail the build when generated API contracts are stale - (41fad94) - 0xdev
#### Refactoring
- (**engine**) scrub internal references from public schema descriptions - (3f0a4f4) - 0xdev
- (**engine**) anchor schema emitter on CARGO_MANIFEST_DIR, scrub internal labels - (5c9862c) - 0xdev
- (**web**) retire hand-written API schemas; real contract typecheck - (44e67e4) - 0xdev
#### Miscellaneous Chores
- (**web**) correct a stale zod reference in a test section comment - (e52e2c0) - 0xdev

- - -

## 1.0.0-rc.10 - 2026-06-10
#### Features
- (**backend**) attach redeemers to instance invitation list for oversight - (8ff3c3f) - 0xdev
- (**backend**) grant per-space role and log redemption on invite acceptance - (cdec591) - 0xdev
- (**backend**) register space-scoped invitation routes - (9c99b73) - 0xdev
- (**backend**) space invite revoke verifies space ownership - (d09776c) - 0xdev
- (**backend**) space-scoped invitation list endpoint - (505f260) - 0xdev
- (**backend**) audit space invite creation (creator, space, role, target) - (d97c9d5) - 0xdev
- (**backend**) clamp space invite role to ceiling and max_uses/TTL to caps - (f27eb76) - 0xdev
- (**backend**) space-scoped invite create with forced scope and system-role rejection - (e5100fe) - 0xdev
- (**backend**) add invite.create and invite.redeem audit actions - (e2f2e34) - 0xdev
- (**backend**) add invite-policy cascade settings (role ceiling + caps) - (d5635c1) - 0xdev
- (**backend**) add scope-filtered invitation list query - (d58bfe2) - 0xdev
- (**backend**) add invite_redemptions table and DB helpers - (7799eaf) - 0xdev
- (**backend**) add site.default_visibility instance setting; post-create reads visibility from DB cascade - (198ce0a) - 0xdev
- (**backend**) add require_space_admin narrow space-settings endpoint - (0f3a65b) - 0xdev
- (**scripts**) add `just loadtest` capacity recipe (oha) - (a774a1d) - 0xdev
- (**web**) extend zod validation to spaces, posts, profiles, users - (53320c1) - 0xdev
- (**web**) add a sign-out account menu to the kanri rail - (2f596c5) - 0xdev
- (**web**) add site default post-visibility to the settings console - (40938ba) - 0xdev
- (**web**) gate the space Members tab on space-admin access - (efe6421) - 0xdev
- (**web**) mount space-scoped invitations view in the space shell - (a179327) - 0xdev
- (**web**) scope-aware InvitationsSurface with per-space roles and redeemed-by - (91b4184) - 0xdev
- (**web**) make invitation composables scope-aware - (586fe59) - 0xdev
- (**web**) space-scoped invitation client fns, redeemer type, boundary schema - (08c3f54) - 0xdev
- (**web**) mount MembersSurface in space shell; retire SpaceMembersSection - (3a21c2c) - 0xdev
- (**web**) mount MembersSurface at /admin/users via house wrapper - (cd617ae) - 0xdev
- (**web**) add scope-aware MembersSurface with inline role edit - (f4dc8dc) - 0xdev
- (**web**) add members view to the space admin nav group - (a8aa4fb) - 0xdev
- (**web**) mount the space settings surface + a system-admin console cross-link - (9965a20) - 0xdev
- (**web**) add the scope-aware SettingsSurface - (06bd724) - 0xdev
- (**web**) add the two-row Inherited/Overridden cascade indicator - (d0ba943) - 0xdev
- (**web**) add SettingControl, a registry-driven control renderer - (be5a9fa) - 0xdev
- (**web**) add the scope-aware settings registry + cascade helpers - (b423150) - 0xdev
- (**web**) validate the highest-risk API responses at the fetch boundary - (71302b1) - 0xdev
#### Bug Fixes
- (**backend**) return 409, not 500, on a registration username race - (213eaf6) - 0xdev
- (**backend**) register the git-remotes routes - (6cb476f) - 0xdev
- (**backend**) let system admins enumerate any space's member roster - (6b0c302) - 0xdev
- (**backend**) floor invite max_uses cap at 1 to prevent a clamp panic on misconfig - (2d01b5c) - 0xdev
- (**backend**) complete default_visibility on the build_test_graph SiteConfig literal - (429b411) - 0xdev
- (**engine**) relax the rate-limit burst under dev_mode for local/e2e - (544b8d2) - 0xdev
- (**scripts**) decode `just --list` as UTF-8 in the justfile smoke test - (773a5aa) - 0xdev
- (**theme**) authenticate the reader admin bar via session cookie - (3516b56) - 0xdev
- (**web**) deconflict the new-post FAB from the reader bar - (b718251) - 0xdev
- (**web**) persist clearing a wiki page parent - (9211172) - 0xdev
- (**web**) redirect /pages/:slug and /library/:name to their admin editors - (72b19e2) - 0xdev
- (**web**) make useFormSnapshot dirty tracking reactive before first snapshot - (a48404c) - 0xdev
- (**web**) route settings sub-tabs to their /admin/settings paths - (0b09399) - 0xdev
- (**web**) gate instance-only invitation actions to instance scope; wire invitation boundary schema - (59b330f) - 0xdev
- (**web**) persist clearing an inheritable override (send empty string, not undefined) - (16e8f20) - 0xdev
- (**web**) let an inheritable override engage when the instance default is empty - (12abf88) - 0xdev
- (**web**) relabel the system-admin space chip from 'site admin' to 'instance admin' - (0646df0) - 0xdev
- (**web**) type SettingControl theme-picker emit as string - (ba2e788) - 0xdev
- (**web**) refetch space panels on space change; surface profile fetch errors - (deb6c98) - 0xdev
- (**web**) retry the auth bootstrap after a transient /me failure - (5e3c2cf) - 0xdev
#### Performance Improvements
- (**backend**) index-lookup revoke; batch oversight redeemers - (a5f36f0) - 0xdev
#### Tests
- (**backend**) assert narrow space-settings update preserves infra fields - (d2bfc22) - 0xdev
- (**web**) convert the e2e suite to per-worker server isolation - (a771f05) - 0xdev
- (**web**) per-worker server-isolation harness (proven pilot) - (1849eea) - 0xdev
- (**web**) harden reader-search + command-palette against concurrent churn - (6fe6e0a) - 0xdev
- (**web**) fix wiki tree drag helpers to dispatch a single dragstart - (4487f9d) - 0xdev
- (**web**) realign standalone-pages create flows to the kanri editor - (a04e359) - 0xdev
- (**web**) modernize wiki e2e for the kanri shell + native DnD - (a7c6fa2) - 0xdev
- (**web**) point space-style spec at the /admin/spaces route - (8a9c687) - 0xdev
- (**web**) point layout spec at the /admin/layout route - (c065adb) - 0xdev
- (**web**) make media-privacy space slugs unique per worker - (818eb9c) - 0xdev
- (**web**) exercise the command palette from the editor, its real host - (15d521b) - 0xdev
- (**web**) isolate media spec and use the session-cookie API helper - (dfab7d0) - 0xdev
- (**web**) load git settings via the /admin/settings path - (0ff2b1f) - 0xdev
- (**web**) point remix editor navigation at the /admin/media path - (5a169b4) - 0xdev
- (**web**) disambiguate firewall allowlist Add button from shell sub-nav - (6469363) - 0xdev
- (**web**) navigate to bot protection via admin shell sub-nav - (4bb2e2f) - 0xdev
- (**web**) make categories e2e serial to avoid a cross-worker race - (4031877) - 0xdev
- (**web**) fix RBAC e2e for the 2-tier instance-role model - (9c1f19d) - 0xdev
- (**web**) fix categories e2e route, dark-mode locator, and seed race - (45b9d98) - 0xdev
- (**web**) fix space-permissions e2e auth and route drift - (3c863b1) - 0xdev
- (**web**) align auth e2e with kanri shell routes and logout reality - (ad853d7) - 0xdev
- (**web**) make move spec space-pick race-safe under parallel run - (1cd870b) - 0xdev
- (**web**) point pages spec at /admin/pages, fixme app-bug nav - (fd8e378) - 0xdev
- (**web**) fix snippets spec auth and type-filter assumptions - (ccdae6d) - 0xdev
- (**web**) fix library spec auth and editor route - (dbf5af1) - 0xdev
- (**web**) rebuild trash spec around real round-trips - (23531fd) - 0xdev
- (**web**) repair move spec auth and selectors - (8059a27) - 0xdev
- (**web**) update content spec empty-state text for PostsPanel - (c1f7f13) - 0xdev
- (**web**) repair spoiler-styles editor-preview e2e - (c30f7b9) - 0xdev
- (**web**) point home-sections e2e at the Portal tab - (3af014b) - 0xdev
- (**web**) move component-editor e2e under the theme workspace - (2b3f236) - 0xdev
- (**web**) retarget preview-tabs e2e at surviving tab behavior - (25370fd) - 0xdev
- (**web**) rewrite theme-editor e2e for the token-theme editor - (282f009) - 0xdev
- (**web**) drive theme-save reset via the Colors scope drill-down - (18fb5f1) - 0xdev
- (**web**) point theme-fonts e2e at the current editor route - (50eabc2) - 0xdev
- (**web**) make new-post-modal space selection robust to a multi-space suite - (d01d579) - 0xdev
- (**web**) repair new-post-modal e2e for the /write room + panel launcher - (42c910f) - 0xdev
- (**web**) repair quick-edit e2e for the readable posts endpoint + write room - (2f359f2) - 0xdev
- (**web**) repair floating-sidebar e2e for renamed overlay classes - (cdcfced) - 0xdev
- (**web**) repair notes-editor e2e for the /_kanri editor + collapsed meta rail - (17c175f) - 0xdev
- (**web**) finish the post-editor spec against the write-room chrome - (fd9390d) - 0xdev
- (**web**) realign editor-toolbar-nav with the kanri editor chrome - (e7644cc) - 0xdev
- (**web**) cap e2e workers at 2; add shared e2e helpers - (d300df4) - 0xdev
- (**web**) e2e smoke harness — grant admin a space role; fix auth/editor drift - (c0c23e5) - 0xdev
- (**web**) capture e2e server logs; harden member + git-tab specs - (2ce2e63) - 0xdev
- (**web**) align settings + editor e2e with the current UI - (53c8106) - 0xdev
- (**web**) repair members + settings e2e for the kanri shell - (79b14e2) - 0xdev
- (**web**) e2e for delegated space invitations (redeem, audit, oversight) - (718fc6c) - 0xdev
- (**web**) e2e for space members inline role change + remove - (c642903) - 0xdev
- (**web**) lint Rule 3 - flag non-adapting gray / solid bg-white utilities - (edbb198) - 0xdev
#### Refactoring
- (**web**) narrow the settings registry + surface to the space-settings write model - (1f7c3d3) - 0xdev
- (**web**) consolidate space-panel refetch into a SpaceView :key - (271eefd) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.10 - (b7b5fe6) - 0xdev
#### Style
- (**web**) adapt the theme/component editors + remaining admin chrome to dark mode - (4ba82c2) - 0xdev

- - -

## 1.0.0-rc.9 - 2026-06-08
#### Features
- (**backend**) author-gated draft sharing endpoint + revoke on publish - (bd02f33) - 0xdev
- (**backend**) themed-card payload for auth pages - (e7ab688) - 0xdev
- (**cli**) password-audit command for hash-scheme migration - (9ebe948) - 0xdev
- (**css**) value-aware perf advisories for filter and box-shadow - (2fe39ef) - 0xdev
- (**css**) live preview + effect-centric addons editor - (0db7827) - 0xdev
- (**css**) ship Header Accent and Card Lift built-in addons - (f47fa51) - 0xdev
- (**css**) rich controls for addon parameters - (7e82524) - 0xdev
- (**engine**) per-space RBAC — space-admin delegation + scoped media - (ca761a5) - 0xdev
- (**engine**) widen Typst preview to space authors; retire editor-or-admin shim - (65283b8) - 0xdev
- (**web**) render the non-admin home in the shell; rename /kanri -> /home - (bca1d8c) - 0xdev
- (**web**) house views read RBAC-scoped post sources, not the public feed - (c50878c) - 0xdev
- (**web**) kanri launcher offers house navigation from account pages - (67973fb) - 0xdev
- (**web**) /s/:space renders in the shell; non-admin home opens the space shell - (37f79bc) - 0xdev
- (**web**) /s/:space/:view renders the scope-aware panels (SpaceView) - (4c01c2b) - 0xdev
- (**web**) shell shows space context (name + role chip) + rail tracks the active space - (c32763f) - 0xdev
- (**web**) useShellNav derives the space level (per-space-role tabs + resolved paths) - (d26b725) - 0xdev
- (**web**) space-level nav map (SPACE_DOMAINS + /s/:space resolution) - (f7f90d3) - 0xdev
- (**web**) /admin routes render in HybridShell; /ng -> house Home - (20d014c) - 0xdev
- (**web**) useShellNav derives shell nav from the route - (bad5841) - 0xdev
- (**web**) route->nav map for the scope-primary shell - (8d50de1) - 0xdev
- (**web**) make /ng the contributor home; lock /admin to admins - (1692008) - 0xdev
- (**web**) next-gen hybrid shell (scope-primary navigation), flagged - (0b117a1) - 0xdev
- (**web**) admin dark mode — content follows the theme - (e5c56aa) - 0xdev
- (**web**) per-space management UI + draft-sharing picker - (5b82564) - 0xdev
- (**web**) themed login/register/invite via AuthShell - (218da3d) - 0xdev
- cross-space readable posts source for the house-level views - (142a3b1) - 0xdev
- readable-scoped per-space posts source for the management surface - (6998b98) - 0xdev
#### Bug Fixes
- (**backend**) gate media upload by space + make unlisted truly undiscoverable - (b1dad89) - 0xdev
- (**backend**) replace the stale require_editor_or_admin shim with correct gates - (413389d) - 0xdev
- (**backend**) close RBAC read-path leaks in profile + git history - (da64d33) - 0xdev
- (**css**) addon preview inherits site-wide placements on sub-scopes - (b440779) - 0xdev
- (**editor**) preview wikilinks open the editor, not the admin-locked path - (9199b40) - 0xdev
- (**editor**) wiki page header — centered tag ✕, visible title input, no dup crumb - (86ab1be) - 0xdev
- (**engine**) list a non-existent category as 200 [] not 404 - (be23c94) - 0xdev
- (**security**) resolve real client IP behind trusted proxies - (2b6edb2) - 0xdev
- (**web**) theme-aware post status badges in dark mode - (0d583b6) - 0xdev
- (**web**) the space views scroll (drop ownScroll on /s/:space) - (2041b3f) - 0xdev
- (**web**) make ownScroll pages scroll inside the shell surface - (b23499a) - 0xdev
- (**web**) adapt the space Overview "Your role" value to dark mode - (c674ac6) - 0xdev
- (**web**) resolve space launcher paths; guard perm-fetch races; drop dead ref - (8a32b1d) - 0xdev
- (**web**) one launcher on /admin; map the pages atom + coverage guard; drop dead ref - (9f9b303) - 0xdev
- (**web**) /ng is a non-admin home, not an admin redirect-loop - (6408573) - 0xdev
- (**web**) accent colors follow dark mode across pages, layouts & ng - (f88ff95) - 0xdev
- (**web**) editor & admin chrome follows the light/dark theme - (023e7b1) - 0xdev
- (**web**) don't attempt the admin-only Typst LSP for non-admin authors - (ad96573) - 0xdev
- (**web**) correct stale 5-tier role buckets in security + invite UI - (c50b4a7) - 0xdev
- (**web**) make the Profile page scroll + add a push recipe - (ece153f) - 0xdev
#### Documentation
- fix SECURITY.md release org and refresh the verification guide - (3f7a8de) - 0xdev
#### Tests
- (**theme**) track the sakka-card hook class in hub-card dispatch test - (56bbef7) - 0xdev
- (**web**) SpaceView renders the right panel per view + graceful not-found - (fcba081) - 0xdev
- (**web**) guard house view paths resolve; launcher lists views - (e459608) - 0xdev
- (**web**) route-driven HybridShell tests; drop dead shell code - (d7b179c) - 0xdev
#### Build system
- add prod-serve recipe to pentest the production artifact - (4aa605c) - 0xdev
#### Refactoring
- (**auth**) argon2id-only password verification, drop bcrypt - (9239e43) - 0xdev
- (**db**) remove the unrouted, unfiltered search helper - (f7ff369) - 0xdev
- (**engine**) preview-guard infrastructure + shared test AppState builder - (48b2cce) - 0xdev
- (**web**) unify the post list on the scope-aware PostsPanel - (eac0bec) - 0xdev
- (**web**) rename the "ng" shell codename to "kanri" - (67eb815) - 0xdev
- (**web**) retire BundleLayout; unify nav on the scope-primary shell - (bd0c74b) - 0xdev
- (**web**) HybridShell is a route-driven house-level layout - (5531d04) - 0xdev
- (**web**) tokenize the rail active-highlight as a constant token - (d9f3a26) - 0xdev
- (**web**) bundle layout owns page scroll by default - (ce0479a) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.9 - (0b5cb5a) - 0xdev
- (**vet**) exempt the lightningcss dependency tree + gate bumps on vet - (fc535e0) - 0xdev
- (**web**) lint hardcoded indigo/blue accent utility classes - (7f63e99) - 0xdev
- (**web**) lint against inlining light theme-token values in styles - (2265230) - 0xdev
#### Style
- (**web**) adapt media/invitations/library/spaces/snippets + content components to dark mode - (fca1b47) - 0xdev
- (**web**) adapt admin config pages + form components to dark mode - (e07d6af) - 0xdev
- (**web**) adapt Settings sub-pages + Profile to dark mode - (3943616) - 0xdev

- - -

## 1.0.0-rc.8 - 2026-06-04
#### Features
- (**css**) ship CRT Screen built-in addon + make slot contract real - (4f2d030) - 0xdev
- (**css**) add the /admin/addons editor - (8f6dd5c) - 0xdev
- (**css**) admin API for managing addon placements - (9948443) - 0xdev
- (**css**) serve placed addons as a per-scope addons.css sheet - (c85e26a) - 0xdev
- (**css**) resolve a placed addon to final CSS (scan_placement) - (7b3ef67) - 0xdev
- (**css**) load CSS-extension addon file-packages - (be8fba2) - 0xdev
- (**css**) persist CSS-extension addon placements - (1ef356e) - 0xdev
- (**css**) map catalog slots to theme containers via theme.toml [slots] - (54440cc) - 0xdev
- (**css**) add CSS-extension slot catalog + slot-aware scan entry point - (cbc7e5e) - 0xdev
- (**css**) namespace @keyframes per addon to prevent collisions - (764429b) - 0xdev
- (**css**) add sandboxed CSS-extension scanner - (7b1b34f) - 0xdev
- (**theme**) auth pages resolve their assigned theme's background (Light) - (caff373) - 0xdev
- (**theme**) per-space backgrounds + decoration (theme-aware render) - (18b9649) - 0xdev
- (**theme**) thread each page's scope onto <body data-scope> - (fe31ac4) - 0xdev
- (**theme**) per-scope background + decoration endpoints - (60f4105) - 0xdev
- (**theme**) add background/decoration defaults to ThemeManifest - (8b0d42f) - 0xdev
- (**theme**) theme customization map - (db73c62) - 0xdev
- (**theme**) aggregate per-scope token overrides endpoint - (687f7c9) - 0xdev
- (**theme**) per-space token scope selector in the editor - (357e910) - 0xdev
- (**theme**) render per-space and homepage token deltas - (3c4cb59) - 0xdev
- (**web**) add Addons admin nav entry - (2765806) - 0xdev
#### Bug Fixes
- (**build**) keep precompressed + cached output in sync after injection - (4aa7325) - 0xdev
- (**deps**) bump rand past RUSTSEC-2026-0097 (0.8.6/0.9.4/0.10.1) - (0ae78b1) - 0xdev
- (**theme**) sanitize background/decoration values before they reach CSS - (2c70e29) - 0xdev
- (**theme**) validate assignment slug + gate theme-configs PUT as admin - (7689955) - 0xdev
- (**theme**) include sky in the background effect allowlist - (9df72b7) - 0xdev
- (**web**) make the Addons page scroll + show its sidebar icon - (aa8a28d) - 0xdev
#### Performance Improvements
- (**media**) batch bulk-op row lookups, commit moves in one transaction - (1b438ee) - 0xdev
- (**theme**) resolve per-scope appearance in one query - (54158b6) - 0xdev
- batch per-row DB lookups in post, contributor & profile read paths - (2bca82d) - 0xdev
#### Build system
- add `just audit` for the full dependency-safety gate - (5d635cc) - 0xdev
#### Refactoring
- (**css**) extract the CSS scanner into its own crate (sakka-css) - (da740f5) - 0xdev
- (**theme**) collapse the editor to one scope selector; bg/deco on the unified axis - (ee194f0) - 0xdev
- (**theme**) fold the customization map into a theme detail hub - (642bc55) - 0xdev
#### Miscellaneous Chores
- (**ci**) add Wallace css-code-quality scoring to analyze:css - (189e879) - 0xdev
- (**ci**) add Project Wallace CSS health metrics to the web pipeline - (de37155) - 0xdev
- (**deny**) drop stale RUSTSEC-2026-0097 ignore - (5f0c7f0) - 0xdev
- (**deps**) refresh all dependencies + cargo-vet baseline - (804dfab) - 0xdev
- (**theme**) remove retired page/homepage bg-effect + decoration settings - (ba32b19) - 0xdev
- (**version**) 1.0.0-rc.8 - (7569237) - 0xdev

- - -

## 1.0.0-rc.7 - 2026-06-02
#### Features
- (**api**) expose token cssVar mapping on GET tokens - (e6a14a1) - 0xdev
- (**api**) per-scope theme structural-variant endpoint - (97d16ea) - 0xdev
- (**content**) theme template inheritance via theme.toml inherits - (2dfc996) - 0xdev
- (**content**) expose space archetype to templates - (0e8c54b) - 0xdev
- (**content**) add archetype field to SpaceConfig - (1324947) - 0xdev
- (**content**) add built-in archetype registry - (8012f54) - 0xdev
- (**engine**) apply per-page theme token + structure overrides on the site - (30ababc) - 0xdev
- (**engine**) theme static + token inheritance in the build - (c9a08e3) - 0xdev
- (**engine**) emit theme identity tokens into the build CSS - (7ca8bf7) - 0xdev
- (**theme**) data-driven hub cards, de-hardcode the identity dispatch - (bcae802) - 0xdev
- (**theme**) make the terminal/editorial/codex cards responsive - (f53451f) - 0xdev
- (**theme**) export/import theme packages - (4f896bf) - 0xdev
- (**theme**) hub cards dispatch by space theme, not archetype - (b99279b) - 0xdev
- (**theme**) editorial + codex themes (migrate skins to tokens) - (516f75d) - 0xdev
- (**theme**) dark-mode token editing - (7b5c523) - 0xdev
- (**theme**) editable manifest for vanilla-base (the root is now tokenized) - (1785812) - 0xdev
- (**theme**) structural-variant contract + terminal gesture toggles - (908a723) - 0xdev
- (**theme**) tokenize the terminal skin to global theme tokens - (2bef29f) - 0xdev
- (**theme**) per-scope token customization endpoints - (ecee7c0) - 0xdev
- (**theme**) theme manifest with editable surface + JSON Schema - (df9e713) - 0xdev
- (**theme**) terminal as an inherited theme (proves identity = theme) - (d78a55b) - 0xdev
- (**theme**) DTCG identity-token vocabulary + token-to-CSS emitter - (53747df) - 0xdev
- (**theme**) self-hosted OFL fonts for editorial + codex archetypes - (3a814a5) - 0xdev
- (**theme**) archetype card styles - (0565c47) - 0xdev
- (**theme**) archetype card partials + home dispatch - (e181d54) - 0xdev
- (**web**) quote cssString tokens in the editor live preview - (714b2f7) - 0xdev
- (**web**) render theme manifest controls grouped by namespace - (61be965) - 0xdev
- (**web**) token themes use the rich theme editor, not a flat sidebar - (981dd20) - 0xdev
- (**web**) bg-effect + decoration settings in the token theme editor - (95bd686) - 0xdev
- (**web**) unified adaptive theme editor; remove the editor fork - (ed889d6) - 0xdev
- (**web**) manifest-driven theme editor - (1ed10fc) - 0xdev
- wire vanilla-base's editable tokens into its CSS - (96bfc9f) - 0xdev
#### Bug Fixes
- (**api**) cover the theme customization routes in ROUTE_POLICIES - (4ccb871) - 0xdev
- (**ci**) make image publish amd64-only - (13e046f) - 0xdev
- (**engine**) theme CSS must revalidate, not cache immutably for a year - (f84e2d0) - 0xdev
- (**engine**) build static for every theme, not just used ones - (096fbdf) - 0xdev
- (**engine**) rebuild the site when a space's config changes - (7629f3a) - 0xdev
- (**engine**) default archetype to None on DB-backed SpaceConfig - (8644fa2) - 0xdev
- (**theme**) radius token uses px to match its declared editor range - (be4f2ed) - 0xdev
- (**web**) guard cssStrings against a not-yet-rebuilt backend - (fa63e38) - 0xdev
- (**web**) pin theme-preview colour mode to avoid black-on-black code - (2098aab) - 0xdev
- (**web**) View Site opens the public site, not the dashboard - (58de2d1) - 0xdev
- (**web**) route token-delta themes to the manifest editor - (8d68cd4) - 0xdev
- (**web**) resolve legacy /themes/:slug links to /admin/themes - (3858abc) - 0xdev
- 1.0-rc.7 security hardening + LSP status diagnostic - (8c2253a) - 0xdev
#### Tests
- (**content**) end-to-end lock for theme inheritance - (7637d9a) - 0xdev
- (**content**) render regression test for archetype card dispatch - (d2752da) - 0xdev
- (**security**) guard the admin-only theme routes in ROUTE_POLICIES - (e860e08) - 0xdev
- (**theme**) strengthen token emitter + build-injection coverage - (5b1012c) - 0xdev
#### Build system
- (**dev**) justfile dev workflow with script tests + type-checking - (5e19961) - 0xdev
#### Refactoring
- (**content**) remove vestigial archetype scaffolding - (0f7e2b9) - 0xdev
- (**content**) extract archetype::resolve helper for SpaceView - (acc0049) - 0xdev
- (**dev**) replace devrun.py with justfile + scripts/ - (c2df6ac) - 0xdev
- (**engine**) tower-governor for per-IP rate limits - (60b23c3) - 0xdev
- (**theme**) density as a named structure variant - (bf84c8b) - 0xdev
- (**web**) disambiguate InvitationTheme from ThemeInfo - (737eea9) - 0xdev
#### Miscellaneous Chores
- (**version**) 1.0.0-rc.7 - (1387d9b) - 0xdev

- - -

## 1.0.0-rc.6 - 2026-05-26
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**container**) install tinymist LSP for the kanri editor - (a028954) - 0xdev
- (**deploy**) molecule default scenario, podman driver - (c5bdadf) - 0xdev
- (**deploy**) caddy role — TLS edge with auto-ACME, reverse proxy to sakka - (25b71d6) - 0xdev
- (**deploy**) sakka role — podman quadlet, sakka.toml, ignite-key - (d9a589d) - 0xdev
- (**deploy**) common role — firewalld, SELinux, timezone, chrony - (68fa265) - 0xdev
- (**devrun**) --podman mode passes through to the production image - (7443027) - 0xdev
- (**engine**) change-password endpoint + admin reset-password endpoint - (1dd5f9d) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) change-password Settings form + admin reset-password modal - (ed920db) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**ci**) quote woodpecker substitution scalars - (fee4ebd) - 0xdev
- (**ci**) publish image without privileged mode - (c5d89a7) - 0xdev
- (**ci**) privileged publish-image step + regex char-classes in evaluate - (b978b37) - 0xdev
- (**ci**) double-escape regex parens in evaluate expression - (a9db721) - 0xdev
- (**ci**) publish-image YAML form + skip chore-version push pipeline - (1f9d7f6) - 0xdev
- (**ci**) widen tag-trigger regex to fire on package-prefixed tags - (7c894ef) - 0xdev
- (**ci**) pipe MINISIGN_PASSWORD via stdin so the sign step doesn't hang - (f967ec0) - 0xdev
- (**ci**) bump cargo-vet exemptions for rustls-webpki + thin-vec - (9bce625) - 0xdev
- (**ci**) exempt RUSTSEC-2026-0097 (rand unsoundness) from cargo-deny - (0961b2e) - 0xdev
- (**container**) bump runtime to AlmaLinux 10 for glibc 2.36+ - (e5a50df) - 0xdev
- (**devrun**) use pnpm instead of npm in build_frontend and run_tests - (3004681) - 0xdev
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) bump rustls-webpki and thin-vec for RUSTSEC advisories - (0ae99e7) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
- (**web**) outline and navigator behave like sibling menus in shared slot - (cd80dc0) - 0xdev
- (**web**) editor chrome spans full viewport + Back-button landing - (803177d) - 0xdev
- (**web**) outline pinned panel fills full column height - (269f500) - 0xdev
- (**web**) UsersPage Invite button RouterLink targets correct route name - (ed51ec1) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
- (**web**) update bundles test to reflect editor bundle's atoms-list landing - (1940d07) - 0xdev
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Build system
- swap kaniko for docker-buildx in publish-image (kaniko has no multi-platform support) - (b3794bb) - 0xdev
- build each arch once, multi-arch container, fix broken-frontend standalone - (7c79d0c) - 0xdev
- collapse engine/web cog packages to single workspace version - (37dd561) - 0xdev
- run cargo + cargo-deny + pnpm audits in cog pre_bump_hooks - (f39df0a) - 0xdev
#### Refactoring
- (**devrun**) default to debug build, opt-in release via positional arg - (a2be654) - 0xdev
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
- (**web**) move change-password form from Settings to ProfilePage - (8f24d19) - 0xdev
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**deploy**) scaffold ansible structure under deploy/ansible - (fad9fe4) - 0xdev
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev
- (**version**) 1.0.0-rc.6 - (031b7c1) - 0xdev
- (**version**) web-1.0.0-rc.4 - (9900aa1) - 0xdev
- (**version**) engine-1.0.0-rc.5 - (10bb6ce) - 0xdev
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev
- (**version**) engine-1.0.0-rc.4 - (4669f96) - 0xdev
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**version**) engine-1.0.0-rc.3 - (b40bd03) - 0xdev
- (**version**) engine-1.0.0-rc.2 - (9179179) - 0xdev
- (**version**) engine-1.0.0-rc.1 - (b29dcce) - 0xdev
- (**version**) engine-1.0.0-rc.0 - (846bc75) - 0xdev
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- pre-notes-editor snapshot — rollback target if notes editor reverts - (807b020) - 0xdev
- pre-admin-theme snapshot — rollback target if admin theme reverts - (06656ae) - 0xdev
- pre-phase-3 editor snapshot — rollback target if redesign reverts - (04a0ba8) - 0xdev
- ignore .superpowers/ (brainstorm session artifacts) - (ba614eb) - 0xdev
- ignore .pnpm-store/ at repo root - (6ac21a4) - 0xdev
- ignore Python __pycache__ and .pyc - (701f09b) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev
- migrate cog.toml to cocogitto 7.0 + fix changelog dates - (0eb6aad) - 0xdev

- - -

## web-1.0.0-rc.4 - 2026-05-25
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**web**) private-media lock icon, toggle button, S3 limitation warning - (d19144d) - 0xdev
- (**web**) drag-source dimming + drop-target outline for tree DnD - (9ca9ce9) - 0xdev
- (**web**) top-level drop zone for promoting wiki child to root - (f69be62) - 0xdev
- (**web**) NavigatorPanel wires tree drag-drop reparenting - (a4559f0) - 0xdev
- (**web**) useTreeDragDrop composable for tree reparent drag state - (8a061e8) - 0xdev
- (**web**) wire wiki contributor stack on EditorPage + E2E scenarios - (f8dc411) - 0xdev
- (**web**) UserProfilePage with /u/:identity route - (997b4dc) - 0xdev
- (**web**) Contributor types + useContributors / useUserProfile composables - (76bc969) - 0xdev
- (**web**) EditorPage binds wiki breadcrumbs + NavigatorPanel tree mode - (008c3d3) - 0xdev
- (**web**) ParentPicker for wiki hierarchy assignment - (0739e9e) - 0xdev
- (**web**) NavigatorPanel mode='tree' with recursive collapsible tree - (bc72662) - 0xdev
- (**web**) useWikiHierarchy composable for hierarchical pages - (782901b) - 0xdev
- (**web**) split parent field into parent_category + parent_slug - (92e16c9) - 0xdev
- (**web**) live-mode backend autosave for notes + wiki editors - (3e71a07) - 0xdev
- (**web**) wiki mode picks up notes-mode chrome rules — live, no publish - (e6921c1) - 0xdev
- (**web**) EditorPage routes to WikiPageHead in wiki-mode spaces - (c8d5b29) - 0xdev
- (**web**) WikiPageHead component for wiki-mode editor chrome - (2485d56) - 0xdev
- (**web**) editor bundle directRoute bypasses atom sidebar - (23cb12e) - 0xdev
- (**web**) gate write affordances on per-space role - (08cc362) - 0xdev
- (**web**) useSpaceRole composable with 30s TTL cache - (85250c0) - 0xdev
- (**web**) MySpacePermission type and getMySpacePermission() client fn - (8660197) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**web**) pin fast-uri and ws transitive deps to patched versions - (743000d) - 0xdev
- (**web**) edited-by label falls back to username on empty display name - (12d9e72) - 0xdev
- (**web**) edited-by link routes to /u/<identity> not /u/<display_name> - (6d38c22) - 0xdev
- (**web**) autosave fires when ParentPicker changes parentCategory/Slug - (15ef17a) - 0xdev
- (**web**) ParentPicker dropdown can no longer get stuck open - (79e1a8f) - 0xdev
- (**web**) reload tree-open state when NavigatorPanel space changes - (cb8eb78) - 0xdev
- (**web**) useDraftAutosave scopes "new post" key by (space, category) - (fb4a224) - 0xdev
- (**web**) NavigatorPanel #tag search now matches on actual tags - (dd0b0a8) - 0xdev
- (**web**) wikilink autocomplete now works in LSP mode - (68f32d6) - 0xdev
- (**web**) safelist sidebar atom icons missing in dev mode - (5aa4df9) - 0xdev
- (**web**) gate write affordances by per-space role across palette and posts views - (3b4fabb) - 0xdev
- (**web**) LoginPage uses bundleLandingPath() to honor editor directRoute=/write - (bd8b44e) - 0xdev
- (**web**) hide admin-only affordances for non-admin users (trash, palette) - (09c0f58) - 0xdev
- (**web**) user-management + invitations forms expose binary role dropdown - (be9c4a4) - 0xdev
- (**web**) router/atom-types: collapse to binary 2-tier system role; non-admin users can now navigate - (8578661) - 0xdev
#### Tests
- (**web**) E2E for media privacy — 200/404 by auth, toggle flips access - (1539a3c) - 0xdev
- (**web**) E2E for wiki drag-and-drop reparenting - (a8727f5) - 0xdev
- (**web**) E2E for wiki phase 2 — parent picker, breadcrumb chain, tree navigator - (0bf528d) - 0xdev
- (**web**) E2E smoke spec for wiki phase 1 - (9b2cdd3) - 0xdev
#### Refactoring
- (**web**) skip no-op reparent + document live-proxy contract - (d542d1d) - 0xdev
- (**web**) remove dead wiki-parent picker from LocationBlock - (0fd4335) - 0xdev
- (**web**) isLiveMode in useEditorKind + hasLeftNavigator in EditorPage - (982ea0f) - 0xdev
- (**web**) collapse BundleSwitcher dropdown to a single bidirectional link - (4056fe4) - 0xdev
- (**web**) shared isAdmin computed in useAuth; removes parallel inline role checks - (9a916ab) - 0xdev
#### Miscellaneous Chores
- (**web**) drop deprecated baseUrl from tsconfig.app.json - (f55f3d3) - 0xdev

- - -

## web-1.0.0-rc.3 - 2026-05-22
#### Features
- (**web**) CommandPalette: universal index + kind-first ranking + scope-lock - (501f958) - 0xdev
- (**web**) CommandPalette: wider panel + #tag prefix search - (85da474) - 0xdev
- (**web**) wire slugInfoMap into all 5 EditorMetaRail mount sites for graph titles - (6fb3286) - 0xdev
- (**web**) local graph view in EditorMetaRail (1-hop neighborhood) - (fd786f7) - 0xdev
- (**web**) note templates: pick from _templates/ category when creating notes - (6489cb7) - 0xdev
- (**web**) daily notes: today's-note button + auto-creation flow - (7605d43) - 0xdev
- (**web**) CommandPalette indexes notes across spaces (quick switcher) - (5c0be67) - 0xdev
- (**web**) NavigatorPanel tag rows derive from cache + clickable to seed search - (9d2d85f) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) CommandPalette 'New note in <space>' commands per notes space - (6596a5c) - 0xdev
- (**web**) ContentPage flips new-button label to 'New Note' for notes spaces - (bae1725) - 0xdev
- (**web**) Note info section in EditorMetaRail (slug rename, license, delete) - (0664c95) - 0xdev
- (**web**) tag-click on NoteHead filters NavigatorPanel by tag - (29959f5) - 0xdev
- (**web**) notes-mode breadcrumb in TopBar (space name + clickable segments) - (8135863) - 0xdev
- (**web**) wire NavigatorPanel into EditorPage with LeftAppRail toggle - (4f283a8) - 0xdev
- (**web**) NavigatorPanel for notes-mode multi-doc browsing - (d27268e) - 0xdev
- (**web**) wire preview wikilink resolution + broken styling - (48072a5) - 0xdev
- (**web**) frontend wikilink resolver utility + tests - (932ad1c) - 0xdev
- (**web**) Cmd/Ctrl+click on [[slug]] in editor jumps to that note - (916e920) - 0xdev
- (**web**) wire [[ autocomplete into CodeMirror via reactive Compartment - (2d35a91) - 0xdev
- (**web**) wikilink [[ autocomplete CompletionSource for CodeMirror - (5235966) - 0xdev
- (**web**) useSpaceNotesCache composable + listPostsLight client method - (70662db) - 0xdev
- (**web**) wire EditorMetaRail into all 5 OutlinePanel placement sites in notes mode - (30b3071) - 0xdev
- (**web**) EditorMetaRail container with stacked sections - (ec39ab0) - 0xdev
- (**web**) ForwardLinksPanel and useForwardLinks composable - (5aa6fb8) - 0xdev
- (**web**) BacklinksPanel for notes-mode right rail - (a53d591) - 0xdev
- (**web**) getBacklinks API client method + BacklinkRef type - (60d9237) - 0xdev
- (**web**) notes-mode autosave defaults to 500ms (vs 2000ms blog) - (239e5d1) - 0xdev
- (**web**) hide Publishing section in SettingsTab for notes mode - (8717d55) - 0xdev
- (**web**) branch editor head and tab strip on space.space_type - (9b7bac3) - 0xdev
- (**web**) NoteHead component for notes-mode editor chrome - (774b168) - 0xdev
- (**web**) useEditorKind composable for space-type-aware editor branching - (b574061) - 0xdev
- (**web**) keyboard nav in search dropdown + filter the whole settings UI - (0efb4d6) - 0xdev
- (**web**) per-setting search with jump-to-and-highlight + title-bar placement - (8ee77f5) - 0xdev
- (**web**) local-draft autosave interval setting - (3221d2a) - 0xdev
- (**web**) spell-check toggle for the code editor - (a7847b8) - 0xdev
- (**web**) Vim mode toggle for the code editor - (9cd071e) - 0xdev
- (**web**) search/filter input in the settings dialog left-nav - (144893b) - 0xdev
#### Bug Fixes
- (**web**) Playwright RBAC spec: align expectations with dev-mode auth + reduce auth-rate-limit pressure - (0d94958) - 0xdev
- (**web**) BundleLayout sidebar Search button now opens palette (was referencing undefined openPalette) - (4a85654) - 0xdev
- (**web**) RBAC sweep — palette nav items filtered by system role - (46bbc38) - 0xdev
- (**web**) guard against undefined tags in NavigatorPanel (backend transitional shape) - (82180c9) - 0xdev
- (**web**) hoist CommandPalette to App.vue (works in bare-layout) + wire TopBar search field - (afb6205) - 0xdev
- (**web**) reload post when navigating between notes within same EditorPage mount - (8637cbd) - 0xdev
- (**web**) wikilink autocomplete: merge into typst override (was double-autocompletion config conflict) - (3b4f9a9) - 0xdev
- (**web**) sanitize NavigatorPanel section state load (only accept known keys, boolean values) - (93ea221) - 0xdev
- (**web**) share notes ref per space in useSpaceNotesCache (avoid dual-ref divergence) - (969cfbf) - 0xdev
- (**web**) route wikilink jumps to /write/... (not /admin/posts/, which 404'd) - (f4a89e1) - 0xdev
- (**web**) invalidate space notes cache on logout (cross-user leak) - (90aeb00) - 0xdev
- (**web**) autosaveIntervalMs ref + per-kind watch (was computed, broke user override) - (3b90a79) - 0xdev
- (**web**) keep highlighted search result scrolled into view - (72a7837) - 0xdev
#### Tests
- (**web**) Playwright E2E for RBAC across roles and visibility tiers - (5c1f4a0) - 0xdev
- (**web**) Playwright E2E for full notes graph workflow - (45c06df) - 0xdev
- (**web**) extract resolveJump utility for routing regression coverage - (c1bb478) - 0xdev
#### Refactoring
- (**web**) extract useNotesEditor composable from EditorPage - (3dcb4d7) - 0xdev
- (**web**) extract rankPosts utility (consolidates duplicate ranking in NavigatorPanel + wikilinkAutocomplete) - (8f01390) - 0xdev
- (**web**) extract noteRoute() helper + use slugInfoMap for O(1) lookups - (9f8345a) - 0xdev
- (**web**) NavigatorPanel notesByCategory computed Map (was O(N×C) per render) - (d5ea8bc) - 0xdev
- (**web**) extract EditorSidebar shell from 5 duplicate placement sites - (5a9b547) - 0xdev
#### Miscellaneous Chores
- (**version**) web-1.0.0-rc.3 - (17961f7) - 0xdev

- - -

## web-1.0.0-rc.2 - 2026-05-18
#### Features
- (**web**) keyboard navigation in the outline panel - (5ea9ce5) - 0xdev
- (**web**) collapse / expand sections in the outline - (92d2bdd) - 0xdev
- (**web**) outline search/filter - (e40e06e) - 0xdev
- (**web**) high-contrast palette + strong focus ring in Accessibility - (682afd8) - 0xdev
- (**web**) dedicated Accessibility category in settings - (cd19089) - 0xdev
- (**web**) accessibility — Tab moves focus + reduce motion - (e7a9c4d) - 0xdev
- (**web**) line numbers, tab size, and show-whitespace settings for CodeMirror - (e0835f9) - 0xdev
- (**web**) responsive settings dialog — grows on big screens, collapses nav on small - (54a470e) - 0xdev
- (**web**) settings dialog left-nav + scrollable content layout - (2faa6b7) - 0xdev
- (**web**) sync admin + editor theme prefs through the backend - (4930c1c) - 0xdev
#### Bug Fixes
- (**web**) Tab now indents inside the editor instead of moving browser focus - (98c48ed) - 0xdev
- (**web**) settings dialog content scrolls again when it exceeds the viewport - (302094b) - 0xdev
- (**web**) wait for router.isReady() before mounting to kill the CMS-flash - (fd5cc5f) - 0xdev
#### Miscellaneous Chores
- (**version**) web-1.0.0-rc.2 - (27b9756) - 0xdev

- - -

## web-1.0.0-rc.1 - 2026-05-18
#### Features
- (**web**) outline polish — smooth scroll, active path, h4-h6, empty nudge - (8f2bf07) - 0xdev
- (**web**) Pinned outline placement (VS Code-style window chrome) - (2df693e) - 0xdev
- (**web**) Layout previewer reflects Inline vs Floating placement - (e22bedb) - 0xdev
- (**web**) VS Code-style floating outline overlay - (8c8f37b) - 0xdev
#### Bug Fixes
- (**web**) outline active item now tracks the real cursor line - (d3ca1bb) - 0xdev
- (**web**) keep Layout-tab segmented controls from being squeezed - (fade4a8) - 0xdev
- (**web**) equal-width segmented control buttons in Layout tab - (4f71fbf) - 0xdev
- (**web**) floating outline sized to content, no double border - (64ee175) - 0xdev
#### Tests
- (**web**) pin OutlinePanel level-1..6, active-path, and empty-state contracts - (91f4076) - 0xdev
#### Refactoring
- (**web**) OutlinePanel typography + truncation + tighter hierarchy - (3e3b7ce) - 0xdev
#### Miscellaneous Chores
- (**version**) web-1.0.0-rc.1 - (dc84338) - 0xdev

- - -

## web-1.0.0-rc.0 - 2026-05-18
#### Features
- (**web**) background preset picker in admin theme - (2390c2d) - 0xdev
- (**web**) display font preference (Serif / Sans) in admin theme - (713ff83) - 0xdev
- (**web**) independent code editor theme override (Match app / Always light / Always dark) - (441c207) - 0xdev
- (**web**) theme cycle button in left rail (Auto -> Light -> Dark) - (d732b0a) - 0xdev
- (**web**) distinct H1/H2/H3 icons in Typst toolbar - (bc13121) - 0xdev
- (**web**) CodeMirror accent-tinted selection + cursor + active line - (23d3656) - 0xdev
- (**web**) CodeMirror light/dark theme swap via Compartment - (a83987b) - 0xdev
- (**web**) add Appearance tab to EditorSettingsDialog - (d32f84f) - 0xdev
- (**web**) add AppearanceSettings component (seed + mode + advanced rail) - (5918d6b) - 0xdev
- (**web**) add ColorSeedInput component (native color + hex text) - (800e156) - 0xdev
- (**web**) bootstrap admin theme at app load (import CSS + init composable) - (1bc9d7d) - 0xdev
- (**web**) wire admin tokens into UnoCSS theme config - (f03e3fb) - 0xdev
- (**web**) add useAdminTheme composable (mode resolution, OS following, var application) - (2a36a31) - 0xdev
- (**web**) add admin theme storage keys - (c9172ef) - 0xdev
- (**web**) add generateAdminPalette pure fn with WCAG contrast tests - (38d142d) - 0xdev
- (**web**) add admin-tokens.css with light + dark defaults - (cbc9a34) - 0xdev
- (**web**) add admin theme token list and constants - (8d0f4a0) - 0xdev
- (**web**) editor Phase 3 — restructure into proper editing app - (707ea4c) - 0xdev
- (**web**) soft warnings in publish confirmation modal - (0786eda) - 0xdev
- (**web**) publish/schedule confirmation modal - (e027376) - 0xdev
- (**web**) add OutlinePanel (right content rail) - (8dee791) - 0xdev
- (**web**) add VersionsTab; relocate diff out of editor overlay - (c109a5c) - 0xdev
- (**web**) add SettingsTab composing Publishing/Identity/Presentation/Danger - (ac8ef99) - 0xdev
- (**web**) add PostDangerSection - (82928ae) - 0xdev
- (**web**) add PostIdentitySection (slug rename + move stub) - (ff6c063) - 0xdev
- (**web**) add AttachmentsTab - (37074ee) - 0xdev
- (**web**) wire CodeMirror selection + slash command + TypstToolbar - (759d1a1) - 0xdev
- (**web**) add EditorTab composition shell - (30a2bb7) - 0xdev
- (**web**) add slash command popover + filter logic - (af50a4b) - 0xdev
- (**web**) add SelectionFormatBar component - (4ce417d) - 0xdev
- (**web**) add TypstToolbar component - (fb9bd86) - 0xdev
- (**web**) add Typst insertion catalog - (c49b615) - 0xdev
- (**web**) add ⋯ menu (Duplicate/Delete) to ManuscriptHead - (3cd6e2a) - 0xdev
- (**web**) add inline chip editor to ManuscriptHead - (0248e21) - 0xdev
- (**web**) add click-to-edit dek to ManuscriptHead - (ef7efe6) - 0xdev
- (**web**) add click-to-edit title to ManuscriptHead - (833da7c) - 0xdev
- (**web**) add ManuscriptHead component shell - (eac87d4) - 0xdev
- (**web**) add EditorTabStrip component - (de8fcb3) - 0xdev
- (**web**) add TopBar component (breadcrumb + search placeholder) - (6780598) - 0xdev
- (**web**) add LeftAppRail component - (1e682b9) - 0xdev
- (**web**) add useEditorTabs composable for URL-backed tab state - (6472e49) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web**) editor takes over full viewport (bare layout) - (74adb4c) - 0xdev
- (**web**) add public-site FAB injection script - (7696cde) - 0xdev
- (**web**) add Preferences section to profile with FAB visibility toggle - (fa39e6d) - 0xdev
- (**web**) add TrashEditorView — list + restore, no permanent delete - (d115f05) - 0xdev
- (**web**) add MediaEditorView — upload + recent grid, click to copy URL - (e114b1a) - 0xdev
- (**web**) add PostsEditorView — drafts + recent posts, big New button - (15753cd) - 0xdev
- (**web**) add BundleSwitcher component - (4f22a94) - 0xdev
- (**web**) redirect to default_bundle landing after login - (6312330) - 0xdev
- (**web**) add useBundle composable for reading active bundle from route - (e73fef1) - 0xdev
- (**web**) add buildBundleRoutes generator with view fallback - (79594ca) - 0xdev
- (**web**) add Admin and Editor bundle definitions - (21545eb) - 0xdev
- (**web**) add atom registry with all current admin pages - (a511ca7) - 0xdev
- (**web**) add atom/bundle TypeScript types for persona bundles - (8800447) - 0xdev
- (**web**) DataTable toolbar harmonization - (82a7199) - 0xdev
- (**web**) add toolbar slot to DataTable for integrated toolbar hosting - (5b98abe) - 0xdev
- (**web**) add DataTableToolbar wrapping FilterBar and BulkActionBar - (9087460) - 0xdev
- (**web**) add useTableFilters composable for chained page-level filters - (779c042) - 0xdev
#### Bug Fixes
- (**web**) scroll long EditorDialog content instead of overflowing - (c165836) - 0xdev
- (**web**) smarter word counter that ignores Typst markup - (154b51e) - 0xdev
- (**web**) drop slug from manuscript dateline - (318c3eb) - 0xdev
- (**web**) drop persistent edit border on title and dek, use hover affordance - (c20131f) - 0xdev
- (**web**) remap leftover #d4c890 gold to admin-border so it adapts in dark mode - (b794ed5) - 0xdev
- (**web**) teleport ColorSeedInput picker popover to body to escape modal overflow - (a3f8359) - 0xdev
- (**web**) elevate ColorSeedInput popover so it stands clear of the modal - (8a1725b) - 0xdev
- (**web**) tighten Identity + Danger section layouts in Settings - (0794573) - 0xdev
- (**web**) CoverBlock preview renders for space-scoped media - (a00f1d4) - 0xdev
- (**web**) modal padding + show resolved license name with default suffix - (2e6bcb5) - 0xdev
- (**web**) redesign PublishConfirmModal for easier review - (ecb4ff5) - 0xdev
- (**web**) drop breadcrumb from ManuscriptHead kicker (already in TopBar) - (ee78ffe) - 0xdev
- (**web**) repurpose stale sidebar settings for the new Outline rail - (ada9c23) - 0xdev
- (**web**) keep CodeMirror DOM mounted across tab switches (v-if -> v-show) - (9f4a935) - 0xdev
- (**web**) reflow ManuscriptHead chips from absolute column to inline wrap - (b62c592) - 0xdev
- (**web**) safelist TypstToolbar Carbon icons for UnoCSS scanning - (0e281dd) - 0xdev
- (**web**) stop EditorTab from collapsing the editor body - (509cdbd) - 0xdev
- (**web**) warm rule on inline editor sidebar separator - (4c19722) - 0xdev
- (**web**) FAB lands at /editor/posts instead of broken /write/new - (24d3a24) - 0xdev
- (**web**) add missing nav.pages i18n key - (b25e2f5) - 0xdev
- (**web**) strip default link underline from btn-primary/secondary/danger shortcuts - (41278be) - 0xdev
#### Tests
- (**web**) E2E for Phase 3 editor workflow - (e4d4f6e) - 0xdev
- (**web**) cover PublishConfirmModal warnings + emit contract - (b0be93a) - 0xdev
- (**web**) cover the resolveLicense chain (post -> space -> site) - (28fdd73) - 0xdev
- (**web**) tighten useEditorTabs coverage (array values, reactivity) - (a88301c) - 0xdev
#### Refactoring
- (**web**) use vue-color ChromePicker in ColorSeedInput instead of native input - (d25c11c) - 0xdev
- (**web**) migrate floating bars + tab content to admin tokens - (8f2031b) - 0xdev
- (**web**) migrate Settings sections + OutlinePanel + PublishModal to admin tokens - (e869be6) - 0xdev
- (**web**) migrate ManuscriptHead + EditorTabStrip + TypstToolbar to admin tokens - (3cf243b) - 0xdev
- (**web**) migrate LeftAppRail + TopBar to admin token utilities - (5d01ba1) - 0xdev
- (**web**) extract cover URL helpers + add regression tests - (bcf1cc8) - 0xdev
- (**web**) Settings tab gets a left navigation sidebar - (c0f8613) - 0xdev
- (**web**) move Publish/Schedule from Settings to tab strip - (c5ea84f) - 0xdev
- (**web**) finalize EditorPage cleanup post Phase 3 - (a543467) - 0xdev
- (**web**) trim editor keybindings to Phase 3 set - (ce6c369) - 0xdev
- (**web**) drop header-block drag-reorder (manuscript head has fixed structure) - (a0418de) - 0xdev
- (**web**) remove InsertToolbar (replaced by TypstToolbar) - (a870a2c) - 0xdev
- (**web**) remove EditorSidebar (Media->Attachments tab, History->Versions tab) - (6c236f7) - 0xdev
- (**web**) remove EditorToolbar (replaced by LeftAppRail + TopBar + TabStrip) - (bad02c1) - 0xdev
- (**web**) integrate Phase 3 scaffolding zones into EditorPage - (aae6d90) - 0xdev
- (**web**) replace AdminLayout with atom-driven BundleLayout - (b15d070) - 0xdev
- (**web**) generate router routes from atom/bundle config - (8259da2) - 0xdev
- (**web**) migrate TrashPage to DataTableToolbar with bulk action slot - (f3f63af) - 0xdev
- (**web**) migrate AuditPage to DataTableToolbar + useTableFilters - (fa25152) - 0xdev
- (**web**) migrate UsersPage to DataTableToolbar + useTableFilters - (1bd3a7d) - 0xdev
#### Miscellaneous Chores
- (**version**) web-1.0.0-rc.0 - (4b90c1d) - 0xdev
- (**web**) sync @vue/test-utils + happy-dom from linux workflow - (c03ef9c) - 0xdev
- migrate web from npm to pnpm - (c3c0b5b) - 0xdev

- - -

## engine-1.0.0-rc.5 - 2026-05-25
#### Features
- (**api+web**) expose backend_kind enum on AdminMediaEntry - (2b71ba3) - 0xdev
- (**api+web**) expose is_private in media list responses - (b0b6306) - 0xdev
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**engine**) serve_media gates private files with space-RBAC, 404 for unauthorized - (0d6ef22) - 0xdev
- (**engine**) PUT /api/media/visibility/:path toggles is_private - (55b3152) - 0xdev
- (**engine**) default media.is_private from space visibility on upload - (d3b2e2e) - 0xdev
- (**engine**) canonical_filename_for_variant helper for media variant resolution - (ab448ee) - 0xdev
- (**engine**) media.is_private column + set_visibility + space-role helpers - (b9c9990) - 0xdev
- (**engine**) PATCH /api/profile toggles public_contributions - (dd10488) - 0xdev
- (**engine**) GET /api/users/:identity public profile endpoint - (d9c3d1a) - 0xdev
- (**engine**) GET contributors endpoint with RBAC + opt-in filter - (bc2a6a3) - 0xdev
- (**engine**) PostInfo.last_editor populated from post_contributors - (b7f9385) - 0xdev
- (**engine**) posts::create and posts::update record contributors - (fa6e796) - 0xdev
- (**engine**) instance_host config + local_identity helper - (0568019) - 0xdev
- (**engine**) users.public_contributions opt-in flag + helpers - (63ba5e0) - 0xdev
- (**engine**) sync_from_dir reconciles wiki contributors from git log - (2fd2870) - 0xdev
- (**engine**) sakka-git log_for_path helper returns per-commit metadata - (122aac9) - 0xdev
- (**engine**) post_contributors table + record_edit / record_edit_from_git helpers - (d9a3e83) - 0xdev
- (**engine**) cascade parent_category on category rename - (2426dc7) - 0xdev
- (**engine**) expose parent_category + parent_slug in PostLight - (058bd3c) - 0xdev
- (**engine**) orphan wiki children when parent is purged from trash - (239e25b) - 0xdev
- (**engine**) validate parent on update + slug-rename cascades to children - (ba9bf44) - 0xdev
- (**engine**) validate parent_category + parent_slug on post create - (c3f8da1) - 0xdev
- (**engine**) DB hierarchy helpers — children_of, cascade_slug_rename, orphan_children, cascade_category_rename - (7227da3) - 0xdev
- (**engine**) walk_ancestors helper with 32-hop cycle cap - (a367587) - 0xdev
- (**engine**) PostInfo + CreatePost + UpdatePost expose parent_category + parent_slug - (00a9573) - 0xdev
- (**engine**) Frontmatter.parent_slug + parent_category (parent → parent_slug rename with serde alias) - (d5a3120) - 0xdev
- (**engine**) rename posts.parent -> parent_slug; add parent_category column - (6033a2a) - 0xdev
- (**engine**) add [server].dev_mode field to SiteConfig - (57c9d02) - 0xdev
- (**engine**) GET /spaces/:slug/permissions/me endpoint - (1715304) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
- (**web+engine**) public contributions opt-in toggle on profile page - (8cd5a3f) - 0xdev
#### Bug Fixes
- (**engine**) set private cache-control on private media responses - (44eff80) - 0xdev
- (**engine**) block direct .variants/ access in serve_media - (3a0f083) - 0xdev
- (**engine**) validate /api/users/:identity input length + chars - (9e49cf1) - 0xdev
- (**engine**) contributors endpoint accepts share token like get_one - (decc35a) - 0xdev
- (**engine**) sync_from_dir walks per-codename repo for contributors - (fca21af) - 0xdev
- (**engine**) post_contributors.user_id references users(id) ON DELETE SET NULL - (62fb2f6) - 0xdev
- (**engine**) validate parent against new slug when both change - (efcc575) - 0xdev
- (**engine**) include file mtime as `modified` on single-post API responses - (67af9c0) - 0xdev
- (**engine**) refuse to start without api_token_hash unless [server].dev_mode is enabled - (6b889a7) - 0xdev
- (**engine**) refuse non-loopback bind when api_token_hash is None - (10fc835) - 0xdev
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Tests
- (**engine**) regression for upsert preserving is_private on conflict - (cf08422) - 0xdev
- (**engine**) soft-trash + restore preserves wiki child subtree - (93eb7f4) - 0xdev
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
#### Refactoring
- (**engine**) match log-and-swallow pattern for trash orphan call - (2338c61) - 0xdev
#### Miscellaneous Chores
- (**engine**) silence rustc dead-code + unused-must-use warnings - (81ca3cd) - 0xdev
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## engine-1.0.0-rc.4 - 2026-05-22
#### Features
- (**auth**) add default_bundle field to UserInfo - (cb5d6e2) - 0xdev
- (**engine**) write-path RBAC: auto-grant space-admin on space creation; close open-access shortcut - (fdefa89) - 0xdev
- (**engine**) users.role: collapse 5-tier hierarchy to admin/user (matches locked RBAC model) - (548785a) - 0xdev
- (**engine**) permission API accepts locked-model roles (reader/author/editor/space-admin) - (513ea6c) - 0xdev
- (**engine**) add list_public and list_tags_public DB queries - (9351582) - 0xdev
- (**engine**) apply RBAC pattern to list_lightweight and list_backlinks - (7142b2b) - 0xdev
- (**engine**) RBAC access helpers — require_space_read, can_read_post - (b2a2754) - 0xdev
- (**engine**) post_shares table + space_permissions default role update - (5125ac9) - 0xdev
- (**engine**) admin-bar FAB shows 'Add note' on notes-space index pages - (6872d55) - 0xdev
- (**engine**) lightweight posts list endpoint for autocomplete + navigator - (e35df8d) - 0xdev
- (**engine**) backlinks endpoint + context_snippet utility - (66432a4) - 0xdev
- (**themes**) inject FAB script tag in base layout - (29054d7) - 0xdev
- (**web**) PostLight carries tags; navigator scopes tag view to current space - (3ed8080) - 0xdev
- (**web**) persona bundles + editor-as-own-room - (1b709d7) - 0xdev
#### Bug Fixes
- (**engine**) RBAC sweep — important/minor backend findings - (63fa492) - 0xdev
- (**engine**) RBAC sweep — critical leaks in post read endpoints - (9afb35e) - 0xdev
- (**engine**) require auth + filter drafts on backlinks and lightweight endpoints - (278d0b6) - 0xdev
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Tests
- (**engine**) HTTP-layer RBAC tests for sweep endpoints - (72ad60e) - 0xdev
- (**engine**) HTTP-layer integration tests for RBAC on list_lightweight + list_backlinks - (e27d5d8) - 0xdev
#### Miscellaneous Chores
- (**engine**) stage leftover Role::User test updates + bytes dep + proptest seed from RBAC role migration - (21da7ea) - 0xdev
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## engine-1.0.0-rc.3 - 2026-04-29
#### Bug Fixes
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Miscellaneous Chores
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## engine-1.0.0-rc.2 - 2026-04-29
#### Bug Fixes
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Miscellaneous Chores
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## engine-1.0.0-rc.1 - 2026-04-29
#### Bug Fixes
- (**engine**) hide /git/status remote_url from non-admins - (73d5188) - 0xdev
- (**engine**) close 401-vs-404 router-partition oracle - (0ecde1d) - 0xdev
- (**engine**) hide auth-policy keys from public /api/settings - (e50afa8) - 0xdev
- (**engine**) bail on non-empty-but-invalid base_url for WebAuthn - (b0d1f8f) - 0xdev
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Miscellaneous Chores
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## engine-1.0.0-rc.0 - 2026-04-29
#### Bug Fixes
- (**engine**) role-gate lsp_ticket and preview to editor-or-admin - (c3a44e4) - 0xdev
#### Miscellaneous Chores
- (**engine**) fix html_sanitize fuzz assertion and add LSan suppressions - (c305c5b) - 0xdev

- - -

## 0.101.1 - 2026-04-07
### Packages
- engine locked to engine-0.84.0
- web locked to web-0.87.0
### Global changes
#### Bug Fixes
- (**ci**) use commit SHA for release target instead of branch name - (104af29) - 0xdev

- - -

## engine-0.84.0 - 2026-04-07
#### Features
- (**db**) add git_remotes table and spaces.git_remote column - (e2a1030) - 0xdev
- (**git**) per-codename repos with commit, squash, mirror, and push - (590c058) - 0xdev
- per-space git with codename repos - (2024ede) - 0xdev
- wire per-space git through API handlers and admin UI - (9d9a98d) - 0xdev

- - -

## web-0.87.0 - 2026-04-07
#### Features
- per-space git with codename repos - (2024ede) - 0xdev
- wire per-space git through API handlers and admin UI - (9d9a98d) - 0xdev

- - -

## 0.101.0 - 2026-04-07
### Package updates
- web bumped to web-0.87.0
- engine bumped to engine-0.84.0
### Global changes

- - -

## 0.100.3 - 2026-04-06
### Packages
- engine locked to engine-0.83.0
- web locked to web-0.86.1
### Global changes
#### Bug Fixes
- add base_url and target to Woodpecker release plugin for Codeberg - (b67d4c8) - 0xdev

- - -

## 0.100.2 - 2026-04-06
### Packages
- web locked to web-0.86.1
- engine locked to engine-0.83.0
### Global changes
#### Bug Fixes
- rotate minisign signing key - (2e71920) - 0xdev

- - -


## web-0.86.1 - 2026-04-06
#### Bug Fixes
- (**web**) update dependencies to fix vite high-severity CVEs - (9be5bca) - 0xdev

- - -

## 0.100.1 - 2026-04-06
### Package updates
- web bumped to web-0.86.1
### Global changes

- - -

## web-0.86.0 - 2026-04-06
#### Features
- (**web**) add remix editor page and space editor remix dropdown - (ff05037) - 0xdev
- (**web**) add remix API client functions and types - (c172951) - 0xdev
- unified theme resolution + shape and button presets - (efdccf6) - 0xdev
- image remixes system with focal point - (09d04d7) - 0xdev
#### Bug Fixes
- update stale 'default' theme references to 'vanilla-base' - (8892773) - 0xdev
#### Tests
- (**engine**) add regression tests for code review fixes - (f324d6f) - 0xdev
- (**web**) add theme resolution and component E2E tests - (d28129f) - 0xdev
- (**web**) add remix E2E tests - (7129441) - 0xdev

- - -

## engine-0.83.0 - 2026-04-06
#### Features
- (**engine**) add global shape and button component presets - (d90fef1) - 0xdev
- (**engine**) migrate space themes to theme_assignments - (ebf8c71) - 0xdev
- (**engine**) add --cover-focal CSS variable to all card presets - (0006e23) - 0xdev
- (**engine**) resolve remix focal point in build pipeline - (e8ff56e) - 0xdev
- (**engine**) add remix API handler with CRUD and usage tracking - (87feb48) - 0xdev
- (**engine**) add media_remixes table and cover_remix_id on spaces - (47c5ffe) - 0xdev
- unified theme resolution + shape and button presets - (efdccf6) - 0xdev
- image remixes system with focal point - (09d04d7) - 0xdev
#### Bug Fixes
- (**engine**) security + performance fixes from pages/remixes review - (1652382) - 0xdev
- (**engine**) address code review findings - (26d25ab) - 0xdev
#### Tests
- (**engine**) add regression tests for code review fixes - (f324d6f) - 0xdev
- (**engine**) add shape and button component registry tests - (25c1606) - 0xdev
- (**engine**) add 9 remix API integration tests - (768e822) - 0xdev
#### Refactoring
- (**engine**) per-theme CSS var injection in append_component_vars - (46f35e6) - 0xdev
- (**engine**) resolve space themes from theme_assignments - (f604fe9) - 0xdev

- - -

## 0.100.0 - 2026-04-06
### Package updates
- engine bumped to engine-0.83.0
- web bumped to web-0.86.0
### Global changes
#### Bug Fixes
- update stale 'default' theme references to 'vanilla-base' - (8892773) - 0xdev
- ignore sub-directory Cargo.lock files - (858f491) - 0xdev
- track Cargo.lock and sync workspace version to 0.82.0 - (2dfd82c) - 0xdev

- - -

## web-0.85.0 - 2026-04-06
#### Features
- (**engine**) add contacts-to-pages migration - (4f1918c) - 0xdev
- (**web**) wire pages routes and sidebar navigation - (e009950) - 0xdev
- (**web**) add pages list and editor admin pages - (9228ad2) - 0xdev
- (**web**) add pages API client functions and types - (e68bf16) - 0xdev
- (**web**) color scoping drill-down in Style editor - (dcc3ba0) - 0xdev
- (**web**) theme assignments UI, portal theme-scoping, vanilla-base rename - (d0e7f04) - 0xdev
- standalone pages system - (1d3c884) - 0xdev
- card image style presets - (50c08dc) - 0xdev
- add 6 card image style presets with theme-level default - (8ada05a) - 0xdev
- portal theme-scoping, unified theme_configs, and style color scoping - (e47a9d1) - 0xdev
- move bg effects and decoration layers to per-theme storage - (f008993) - 0xdev
#### Bug Fixes
- (**web**) stabilize pages E2E tests for parallel execution - (d7b8cbc) - 0xdev
- spaceSlug reference error and dirty tracking in space editor - (6af8b6e) - 0xdev
- use dynamic theme slug in preview static paths - (7250531) - 0xdev
#### Tests
- (**engine**) add 9 more pages API integration tests - (b707565) - 0xdev
- (**web**) add pages E2E tests, remove contacts.spec.ts - (b1bd594) - 0xdev
- update E2E tests for vanilla-base rename and color drill-down - (3b5951b) - 0xdev
#### Refactoring
- (**web**) remove contacts page, route, and sidebar entry - (5585cb5) - 0xdev
- (**web**) improve theme assignment modal UX - (974760d) - 0xdev
#### Miscellaneous Chores
- (**web**) update package-lock.json - (5e41abe) - 0xdev

- - -

## engine-0.82.0 - 2026-04-06
#### Features
- (**db**) replace theme_component_configs with theme_configs + theme_assignments - (9d27a02) - 0xdev
- (**engine**) add contacts-to-pages migration - (4f1918c) - 0xdev
- (**engine**) integrate standalone pages into build pipeline - (8cfb950) - 0xdev
- (**engine**) add page.html template and nav_pages support in base.html - (0a10228) - 0xdev
- (**engine**) add block renderers and render_page for standalone pages - (35e53a6) - 0xdev
- (**engine**) add pages API handler with CRUD endpoints - (7cbf852) - 0xdev
- (**engine**) add pages table and DB module - (158df11) - 0xdev
- standalone pages system - (1d3c884) - 0xdev
- card image style presets - (50c08dc) - 0xdev
- add 6 card image style presets with theme-level default - (8ada05a) - 0xdev
- portal theme-scoping, unified theme_configs, and style color scoping - (e47a9d1) - 0xdev
- move bg effects and decoration layers to per-theme storage - (f008993) - 0xdev
- theme-scoped portal API, assignments API, and vanilla-base rename - (cd55fbc) - 0xdev
#### Bug Fixes
- (**engine**) add require_admin to invitation-themes endpoint - (03c16cb) - 0xdev
- (**engine**) wrap registration password in Zeroizing for memory safety - (2a20e9d) - 0xdev
- remove inline onload handler from contact-icons CSS link - (6fceb82) - 0xdev
- migrate themes/default/ directory and config on startup - (def997e) - 0xdev
#### Tests
- (**engine**) add 9 more pages API integration tests - (b707565) - 0xdev
- (**engine**) add page routes to auth enforcement manifest - (348e086) - 0xdev
- (**engine**) add route auth enforcement tests - (4c8a9e8) - 0xdev
#### Refactoring
- (**engine**) remove contacts-specific code from builder and config - (8e2288e) - 0xdev

- - -

## 0.99.0 - 2026-04-06
### Package updates
- engine bumped to engine-0.82.0
- web bumped to web-0.85.0
### Global changes
#### Features
- portal theme-scoping, unified theme_configs, and style color scoping - (e47a9d1) - 0xdev
- theme-scoped portal API, assignments API, and vanilla-base rename - (cd55fbc) - 0xdev
#### Bug Fixes
- pin Cargo.lock in CI with --locked to prevent dep drift - (f4bafe1) - 0xdev

- - -

## engine-0.81.0 - 2026-04-04
#### Features
- add layout preset picker to Spaces section type - (e9f036b) - 0xdev
- modular PresetPicker component with blog layout presets - (dc62801) - 0xdev
- add Posts scope to Layout page with reading width, TOC, metadata toggles - (75a7628) - 0xdev
- theme-scoped component configs with per-theme DB storage - (07fe515) - 0xdev
#### Bug Fixes
- portal preview sandbox, flash, and layout-aware rendering - (66d5152) - 0xdev
- spoiler editor UI polish and theme selector - (67a3c8a) - 0xdev
- import landlock::Access trait for from_all/from_read methods - (aa1a614) - 0xdev

- - -

## web-0.84.0 - 2026-04-04
#### Features
- modular PresetPicker component with blog layout presets - (dc62801) - 0xdev
- add Posts scope to Layout page with reading width, TOC, metadata toggles - (75a7628) - 0xdev
- theme workspace navigation with dynamic sidebar - (b5e2b2f) - 0xdev
- theme-scoped component configs with per-theme DB storage - (07fe515) - 0xdev
#### Bug Fixes
- portal preview sandbox, flash, and layout-aware rendering - (66d5152) - 0xdev
- portal section editor UI standardization - (8496475) - 0xdev
- spoiler editor UI polish and theme selector - (67a3c8a) - 0xdev
#### Refactoring
- extract EditorToolbarNav component from editor pages - (6a6bb22) - 0xdev

- - -

## 0.98.0 - 2026-04-04
### Package updates
- web bumped to web-0.84.0
- engine bumped to engine-0.81.0
### Global changes
#### Miscellaneous Chores
- update cargo-vet imports lock - (0501f69) - 0xdev

- - -

## engine-0.80.0 - 2026-04-02
#### Features
- add Landlock runtime sandbox for filesystem and network isolation - (1c76405) - 0xdev

- - -

## 0.97.0 - 2026-04-02
### Package updates
- engine bumped to engine-0.80.0
### Global changes
#### Features
- (**ci**) add cargo-vet supply chain verification, fix minisign signing - (d8219c2) - 0xdev

- - -

## engine-0.79.2 - 2026-04-01
#### Bug Fixes
- check session cookies in try_extract_auth for private posts - (47c36bc) - 0xdev
- add path canonicalization to serve_media - (e0ea0c5) - 0xdev
- harden SVG validation against entity encoding and animation XSS - (1fbc4e1) - 0xdev
- extend image sanitization to GIF, BMP, TIFF, ICO, AVIF - (f98f657) - 0xdev
- use random temp file names for media conversion - (ceb8089) - 0xdev
- wrap ensure_bit_index in transaction to prevent TOCTOU - (4d20718) - 0xdev
- sanitize FTS5 search input to prevent syntax injection - (55996e3) - 0xdev
- invalidate sessions on CLI password reset - (385f672) - 0xdev
- enforce TOTP on OIDC/passkey when MAC requires MFA, add replay protection - (572d564) - 0xdev
- filter secrets from public settings, escape fixture HTML - (b80f638) - 0xdev

- - -

## 0.96.2 - 2026-04-02
### Package updates
- engine bumped to engine-0.79.2
### Global changes

- - -

## engine-0.79.1 - 2026-04-01
#### Bug Fixes
- enforce RBAC on firewall, stats, trash, git, post create, media upload - (6ed8aa9) - 0xdev

- - -

## 0.96.1 - 2026-04-01
### Package updates
- engine bumped to engine-0.79.1
### Global changes
#### Bug Fixes
- (**ci**) enable CRB repo via dnf in container build - (3d09f87) - 0xdev

- - -

## engine-0.79.0 - 2026-04-01
#### Features
- add cards component with shape/depth/border presets - (72608b4) - 0xdev

- - -

## web-0.83.0 - 2026-04-01
#### Features
- add cards component with shape/depth/border presets - (72608b4) - 0xdev

- - -

## 0.96.0 - 2026-04-01
### Package updates
- web bumped to web-0.83.0
- engine bumped to engine-0.79.0
### Global changes
#### Bug Fixes
- (**ci**) use evaluate filter to skip package-tag pipelines - (aec5c6f) - 0xdev

- - -

## web-0.82.0 - 2026-04-01
#### Features
- (**web**) add vue-i18n foundation and extract admin nav strings - (bc8cd83) - 0xdev

- - -

## engine-0.78.3 - 2026-04-01
#### Bug Fixes
- (**ci**) filter tag pipelines to global version tags only - (c43bf3f) - 0xdev

- - -

## 0.95.0 - 2026-04-01
### Package updates
- engine bumped to engine-0.78.3
- web bumped to web-0.82.0
### Global changes
#### Bug Fixes
- (**ci**) filter tag pipelines to global version tags only - (c43bf3f) - 0xdev
#### Documentation
- add CI status badge to README - (34842f6) - 0xdev

- - -

## web-0.81.0 - 2026-03-31
#### Features
- (**web**) rename Home to Portal in admin UI - (50c0325) - 0xdev

- - -

## 0.94.0 - 2026-03-31
### Package updates
- web bumped to web-0.81.0
### Global changes
#### Bug Fixes
- (**ci**) fix ARM cross-compile and container build - (8fa2d7e) - 0xdev

- - -

## web-0.80.1 - 2026-03-31
#### Bug Fixes
- (**web**) sync theme editor scope when clicking preview tabs - (c5ac976) - 0xdev

- - -

## 0.93.1 - 2026-04-01
### Package updates
- web bumped to web-0.80.1
### Global changes

- - -

## web-0.80.0 - 2026-03-31
#### Features
- (**web**) add searchable and pinned props to SearchSelect - (2ac6ee6) - 0xdev
#### Bug Fixes
- (**web**) space editor bugs — Promise.all destructuring, dropdowns, icon UX - (5ac15a6) - 0xdev

- - -

## engine-0.78.2 - 2026-03-31
#### Bug Fixes
- (**engine**) validate media filenames on category icons and space covers - (f57a268) - 0xdev

- - -

## 0.93.0 - 2026-03-31
### Package updates
- engine bumped to engine-0.78.2
- web bumped to web-0.80.0
### Global changes
#### Bug Fixes
- (**ci**) switch release builds from musl to glibc - (d767d4f) - 0xdev

- - -

## engine-0.78.1 - 2026-03-31
#### Bug Fixes
- (**engine**) add backend_name to all test SpaceConfig constructions - (991304a) - 0xdev

- - -

## 0.92.1 - 2026-03-31
### Package updates
- engine bumped to engine-0.78.1
### Global changes
#### Bug Fixes
- (**engine**) add backend_name to all test SpaceConfig constructions - (991304a) - 0xdev
#### Miscellaneous Chores
- add build verification to cog pre-bump hooks - (944f653) - 0xdev

- - -

## web-0.79.0 - 2026-03-31
#### Features
- add CDN backend selector to space editor UI - (e03a6b6) - 0xdev

- - -

## engine-0.78.0 - 2026-03-31
#### Features
- (**engine**) per-space CDN backend selection - (d8da042) - 0xdev
- add CDN backend selector to space editor UI - (e03a6b6) - 0xdev
#### Performance Improvements
- (**engine**) make PostgreSQL pool max_connections configurable - (244abe4) - 0xdev
- simplify vintage image filter from 4 operations to 1 - (61c1296) - 0xdev

- - -

## 0.92.0 - 2026-03-31
### Package updates
- engine bumped to engine-0.78.0
- web bumped to web-0.79.0
### Global changes

- - -

## web-0.78.0 - 2026-03-31
#### Features
- migrate session auth from localStorage Bearer to HttpOnly cookies - (12e7042) - 0xdev
#### Bug Fixes
- (**web**) sandbox HomeSectionsPage preview iframe - (0c1cdc8) - 0xdev
- (**web**) plug memory leaks in PreviewPane - (4860f28) - 0xdev
#### Performance Improvements
- (**web**) throttle PreviewPane mousemove handlers via rAF - (fef6ce7) - 0xdev
- (**web**) replace JSON.stringify dirty tracking with shallow compare - (33efb6d) - 0xdev
#### Refactoring
- (**web**) improve type safety, error visibility, and consistency - (d2d4eea) - 0xdev
- (**web**) decompose InvitationsPage into 2 composables - (9fc6c8f) - 0xdev
- (**web**) decompose ThemeEditorPage into 3 composables - (ccfde70) - 0xdev
- (**web**) decompose EditorPage into 4 composables - (33220d3) - 0xdev
- (**web**) decompose PreviewPane into 3 composables - (fb0fb75) - 0xdev
- name Playwright worker scaling constants - (ae6ede9) - 0xdev

- - -

## engine-0.77.0 - 2026-03-31
#### Features
- (**engine**) add delete_for_user to session management - (d047f7f) - 0xdev
- migrate session auth from localStorage Bearer to HttpOnly cookies - (12e7042) - 0xdev
#### Bug Fixes
- (**engine**) redact contact email from GetIPIntel error messages - (aeb9485) - 0xdev
- (**engine**) reduce share token default TTL from 72h to 24h - (2645a1c) - 0xdev
- (**engine**) add is_https field to remaining test AppState helpers - (b1d0ec9) - 0xdev
- (**engine**) use per-request CSP nonce for preview inline scripts - (762fd09) - 0xdev
- (**engine**) eliminate hardcoded share token secret - (7f7392b) - 0xdev
- (**engine**) unify hmac and sha2 versions across workspace - (1448670) - 0xdev
- add descriptive alt text to semantic cover images - (9ed7c54) - 0xdev
- replace inline onclick with event delegation in wiki index - (8ab3bb0) - 0xdev
#### Performance Improvements
- defer contact-icons.css loading to non-critical path - (839a5f5) - 0xdev
- reduce page-controls backdrop-filter blur to 4px - (e266d8c) - 0xdev
- add aspect-ratio to masonry cards and reduce backdrop-filter blur - (7219ba0) - 0xdev
#### Documentation
- (**engine**) document CSP unsafe-inline rationale for style-src - (69c5b67) - 0xdev
#### Tests
- (**engine**) add 8 security regression tests - (51e401c) - 0xdev
#### Refactoring
- (**engine**) extract magic numbers and deduplicate serve/builder - (a5ec4ff) - 0xdev
- use CSS custom property for cover background images - (75fe8a9) - 0xdev
- use CSS transition tokens instead of hardcoded durations - (b86cf50) - 0xdev
- standardize CSS tokens for z-index, radius, and colors - (83bbbd7) - 0xdev
#### Miscellaneous Chores
- (**engine**) align bcrypt dev-dependency to 0.19 - (5479089) - 0xdev

- - -

## 0.91.0 - 2026-03-31
### Package updates
- engine bumped to engine-0.77.0
- web bumped to web-0.78.0
### Global changes
#### Miscellaneous Chores
- (**ci**) remove E2E steps from CI pipeline - (f31ab7f) - 0xdev

- - -

## engine-0.76.1 - 2026-03-31
#### Bug Fixes
- (**ci**) use subshells for cd web and cap Playwright workers - (84bc02f) - 0xdev

- - -

## web-0.77.1 - 2026-03-31
#### Bug Fixes
- (**ci**) use subshells for cd web and cap Playwright workers - (84bc02f) - 0xdev
#### Performance Improvements
- (**engine**) run builds on dedicated OS thread, not blocking pool - (43c098f) - 0xdev
#### Tests
- (**e2e**) split CPU-heavy tests into @heavy tag with 1-worker CI step - (5852d5a) - 0xdev
- (**e2e**) fix test-isolation issues in 4 specs - (ef31349) - 0xdev
- (**e2e**) fix move and theme-editor parallel flakes - (21f012f) - 0xdev
- (**e2e**) fix 6 stale selectors and parallel flakes across 5 specs - (50d4302) - 0xdev
- (**e2e**) fix admin-bar, editor-settings, and quick-edit specs - (43d028a) - 0xdev
- (**e2e**) mock trash API responses to eliminate parallel flakes - (e84053a) - 0xdev
- (**e2e**) rewrite trash tests with unique slugs + fix editor delete - (4578133) - 0xdev
- (**e2e**) delete converted media bulk/space tests (340 lines removed) - (03b3494) - 0xdev
- (**e2e**) replace Saved text assertion with waitForResponse for Ctrl+S - (9038108) - 0xdev
- (**e2e**) mock API for 6 remaining editor flakes (71/77 passing) - (03f135f) - 0xdev
- (**e2e**) mock save/load API for 2 more editor tests (67/77 passing) - (b227a1d) - 0xdev
- (**e2e**) mock save API for status bar test to eliminate parallel flake - (56bbdbc) - 0xdev
- (**e2e**) fix editor parallel flakes + isolate test data (65/77 passing) - (649ea51) - 0xdev
- (**e2e**) fix editor selectors + skip MergeView tests (63/78 passing) - (e53447f) - 0xdev
- (**e2e**) add auth headers to all editor.spec.ts API fetch calls - (09f5ca1) - 0xdev
- (**e2e**) fix editor preview/save timeouts (31 → 17 failures) - (287a59c) - 0xdev
- (**e2e**) fix 8 editor tests — iframe→Shadow DOM, save status regex - (dea981c) - 0xdev
- (**e2e**) remove 105 trivial visibility-only tests - (03b96f8) - 0xdev
- (**e2e**) fix 27 more stale selector failures across 13 spec files - (06b0d54) - 0xdev
- (**e2e**) fix 116 stale selector failures across 30 spec files - (5cc1caf) - 0xdev
- (**e2e**) add snippets and contacts page specs - (cabc8df) - 0xdev
- (**web**) add 65 vitest tests for critical editor composables - (60775e5) - 0xdev
- convert media bulk selection E2E to vitest + fix upload test - (7d3ab8f) - 0xdev
#### Refactoring
- (**e2e**) final sweep — remove 22 API/trivial tests, delete 2 files - (40dac8e) - 0xdev
- (**e2e**) convert 11 more API-testing E2E to 20 Rust handler tests - (9c92efd) - 0xdev
- (**e2e**) convert 36 API-testing E2E tests to 19 Rust handler tests - (247d729) - 0xdev
- (**e2e**) convert security.spec.ts from 38 E2E to Rust unit tests - (054a2de) - 0xdev

- - -

## 0.90.1 - 2026-03-31
### Package updates
- web bumped to web-0.77.1
- engine bumped to engine-0.76.1
### Global changes
#### Bug Fixes
- (**ci**) use subshells for cd web and cap Playwright workers - (84bc02f) - 0xdev

- - -

## engine-0.76.0 - 2026-03-30
#### Features
- (**engine**) add BuildQueue to serialize site rebuilds - (1d18d21) - 0xdev
- (**engine**) add coalescing git commit queue - (1dd59f3) - 0xdev
- (**engine**) implement interactive CLI setup command - (52e90ca) - 0xdev
- (**engine**) add TOTP enrollment helpers with tests - (c825762) - 0xdev
- (**engine**) add create_admin helper with tests - (9ea5de6) - 0xdev
- (**engine**) add CLI setup subcommand stub - (dbf05a6) - 0xdev
#### Bug Fixes
- (**engine**) replace bare SHA256 with HMAC-SHA256 in canary tokens - (7e2b73c) - 0xdev
#### Performance Improvements
- (**engine**) run builds on dedicated OS thread, not blocking pool - (43c098f) - 0xdev
- (**engine**) dedicate half-core rayon pool for site builds - (e54a550) - 0xdev
#### Tests
- (**engine**) add coverage for ct_check_totp_cli and validation boundaries - (266e5ed) - 0xdev
- add 66 unit tests for security-critical handlers and DB ops - (71a2497) - 0xdev
#### Refactoring
- (**e2e**) convert 11 more API-testing E2E to 20 Rust handler tests - (9c92efd) - 0xdev
- (**e2e**) convert 36 API-testing E2E tests to 19 Rust handler tests - (247d729) - 0xdev
- (**e2e**) convert security.spec.ts from 38 E2E to Rust unit tests - (054a2de) - 0xdev
- (**engine**) deduplicate sha256_hex, use sakka_auth canonical copy - (8a7f442) - 0xdev
#### Miscellaneous Chores
- (**engine**) add qrcode crate for terminal QR rendering - (86d3d77) - 0xdev

- - -

## 0.90.0 - 2026-03-30
### Package updates
- engine bumped to engine-0.76.0
### Global changes
#### Features
- (**engine**) add coalescing git commit queue - (1dd59f3) - 0xdev
#### Bug Fixes
- run container as non-root user - (98eb03f) - 0xdev
#### Tests
- (**e2e**) split CPU-heavy tests into @heavy tag with 1-worker CI step - (5852d5a) - 0xdev
#### Continuous Integration
- split E2E into smoke (every push) and full (tags only) - (8cdcbc4) - 0xdev

- - -

## engine-0.75.2 - 2026-03-29
#### Bug Fixes
- use localhost IP in all auth tests - (e1bc52e) - 0xdev
#### Tests
- add comprehensive MAC policy tests - (5afb2db) - 0xdev

- - -

## web-0.77.0 - 2026-03-29
#### Features
- (**web**) warn when privileged roles have WAN access without MFA - (35e7786) - 0xdev
#### Bug Fixes
- correct changelog dates and stale E2E route references - (22bfde5) - 0xdev
#### Tests
- (**e2e**) add security settings WAN MFA warning tests - (dcbb552) - 0xdev

- - -

## 0.89.0 - 2026-03-29
### Package updates
- web bumped to web-0.77.0
- engine bumped to engine-0.75.2
### Global changes
#### Bug Fixes
- correct changelog dates and stale E2E route references - (22bfde5) - 0xdev

- - -

## engine-0.75.1 - 2026-03-29
#### Bug Fixes
- hard-block WAN login when MFA required but not enrolled - (bfe2f67) - 0xdev

- - -

## 0.88.1 - 2026-03-29
### Package updates
- engine bumped to engine-0.75.1
### Global changes

- - -

## web-0.76.0 - 2026-03-29
#### Features
- (**web**) chip mode for OptionSelect inside FilterSheet - (2e1b2d4) - 0xdev
- (**web**) add mobile filter sheet to FilterBar - (2b6c312) - 0xdev
- (**web**) add mobile card layout to InvitationsPage - (ecb3383) - 0xdev
- (**web**) add mobile card layout to AuditPage - (13ebc90) - 0xdev
- (**web**) add mobile card layout to UsersPage - (43ce0df) - 0xdev
- (**web**) add mobile card layout to TrashPage - (cccb4cb) - 0xdev
- (**web**) add responsive card mode to DataTable - (a8497f9) - 0xdev
- (**web**) add useBreakpoint composable - (0a33f8c) - 0xdev
- (**web**) add role, origin, and date filters to Users page - (80f928a) - 0xdev
- (**web**) add action and date filters to audit log, merge detail column - (caa6c3c) - 0xdev
- (**web**) add identity origin column to admin Users page - (bea1061) - 0xdev
- (**web**) add OptionSelect component and filter composables - (9bb02ee) - 0xdev
#### Bug Fixes
- (**web**) strip browser button chrome via UnoCSS preflight - (7ea1f27) - 0xdev
- (**web**) make filter components full-width inside FilterSheet - (e552838) - 0xdev
#### Refactoring
- (**web**) use table-card UnoCSS shortcut in DataTable - (4d066c0) - 0xdev
- (**web**) refactor TrashPage filters with composables - (67eb494) - 0xdev

- - -

## engine-0.75.0 - 2026-03-29
#### Features
- (**web**) add identity origin column to admin Users page - (bea1061) - 0xdev
#### Performance Improvements
- optimize sky effect — eliminate per-frame allocations - (9fa4e89) - 0xdev

- - -

## 0.88.0 - 2026-03-29
### Package updates
- engine bumped to engine-0.75.0
- web bumped to web-0.76.0
### Global changes

- - -

## web-0.75.0 - 2026-03-28
#### Features
- (**web**) add location and date filters to trash page - (bacf5fb) - 0xdev
- (**web**) standardize FilterBar across all DataTable pages, fix expand bug - (542bc21) - 0xdev

- - -

## 0.87.0 - 2026-03-28
### Package updates
- web bumped to web-0.75.0
### Global changes

- - -

## web-0.74.1 - 2026-03-28
#### Bug Fixes
- (**web**) make invitation URL prominent and show in detail panel - (151d51c) - 0xdev
#### Refactoring
- (**web**) polish firewall page — eliminate ugly browser borders - (ed23ad0) - 0xdev
- (**web**) add IconButton component, fix delete/revoke buttons - (2f56e8f) - 0xdev
- (**web**) upgrade UsersPage to use ConfirmModal and Invite link - (07ea967) - 0xdev

- - -

## 0.86.1 - 2026-03-28
### Package updates
- web bumped to web-0.74.1
### Global changes
#### Performance Improvements
- optimize sky effect — eliminate per-frame allocations - (9fa4e89) - 0xdev

- - -

## engine-0.74.0 - 2026-03-28
#### Features
- last-admin protection and admin MFA enforcement - (d98fe76) - 0xdev

- - -

## 0.86.0 - 2026-03-28
### Package updates
- engine bumped to engine-0.74.0
### Global changes

- - -

## web-0.74.0 - 2026-03-28
#### Features
- add Playwright E2E to CI, simplify container to compile-all - (e0386be) - 0xdev
#### Bug Fixes
- (**web**) correct settings keys in FirewallPage and fix DisclosureSection binding - (0c754e0) - 0xdev
#### Tests
- (**web**) upgrade firewall E2E tests with persistence verification - (8271622) - 0xdev
- Tier 3 sweep — mark smoke tests, add 3 workflow verifications - (d70378e) - 0xdev
- upgrade Tier 2 E2E tests with persistence and workflow verification - (cd8b544) - 0xdev
- upgrade home-sections E2E with save+reload verification - (3609985) - 0xdev
- upgrade new-post-modal + invitations E2E tests - (a56207c) - 0xdev
- upgrade users + permissions E2E tests with workflow verification - (513c344) - 0xdev
- upgrade spaces + categories E2E tests with API verification - (da90609) - 0xdev

- - -

## 0.85.0 - 2026-03-28
### Package updates
- web bumped to web-0.74.0
### Global changes
#### Features
- add Playwright E2E to CI, simplify container to compile-all - (e0386be) - 0xdev

- - -

## engine-0.73.0 - 2026-03-28
#### Features
- (**sakka-db**) add PG NOTIFY triggers for settings/firewall/honeypot - (d1c33cd) - 0xdev
- (**sakka-db**) add notify module for PG LISTEN/NOTIFY - (c956209) - 0xdev
- (**sakka-db**) use TEXT[] for tags on PostgreSQL - (b7811cb) - 0xdev
- (**sakka-db**) add PostgreSQL partial indexes - (b14a74a) - 0xdev
- (**sakka-db**) add cross-database FTS search function - (0a94a3f) - 0xdev
- replace cache polling with LISTEN/NOTIFY on PostgreSQL - (2b54966) - 0xdev
#### Bug Fixes
- prevent sqlite feature leak when building with postgres only - (108ba66) - 0xdev
#### Miscellaneous Chores
- (**sakka-db**) tune PostgreSQL connection pool settings - (ab8b145) - 0xdev

- - -

## 0.84.0 - 2026-03-28
### Package updates
- engine bumped to engine-0.73.0
### Global changes

- - -

## engine-0.72.0 - 2026-03-28
#### Features
- (**sakka-db**) add PostgreSQL migration files - (c6c8b01) - 0xdev
- (**sakka-db**) add dialect module with q() placeholder converter - (632be18) - 0xdev
#### Refactoring
- (**sakka-db**) convert firewall, posts to dialect - (28e3c91) - 0xdev
- (**sakka-db**) convert invitations, audit to dialect - (42e5a0f) - 0xdev
- (**sakka-db**) convert post_access, spaces to dialect - (900069b) - 0xdev
- (**sakka-db**) convert totp through settings to dialect - (be518c8) - 0xdev
- (**sakka-db**) convert api_tokens through sessions to dialect - (c60b7a2) - 0xdev
- (**sakka-db**) add feature flags, Pool type alias, rename migrations - (fa948d6) - 0xdev
- move inline SQL into sakka-db, remove engine sqlx dep - (33bc045) - 0xdev
#### Miscellaneous Chores
- (**sakka-db**) fix unused import warnings under postgres feature - (758a253) - 0xdev

- - -

## 0.83.0 - 2026-03-28
### Package updates
- engine bumped to engine-0.72.0
### Global changes

- - -

## engine-0.71.0 - 2026-03-28
#### Features
- (**auth**) add HMAC-signed stateless share tokens for post access - (8777dd0) - 0xdev
- (**auth**) add bitfield operations for per-post access control - (846e770) - 0xdev
- (**db**) add post access DB layer (bit index assignment, user bitmask CRUD) - (e4f4706) - 0xdev
- (**db**) add post access control columns (bit_index, post_access, share_nonce) - (a848d0e) - 0xdev
- (**effects**) add sky background effect with configurable options - (f332737) - 0xdev
- per-post access control with bitfield grants and signed share tokens - (5eb4dba) - 0xdev
- add admin API for post access grants and share links - (9a80c73) - 0xdev
- enforce visibility checks on reader API for private posts - (82b0515) - 0xdev
- move invitation URL to /invite/ with base58 tokens - (c85cf02) - 0xdev
- wire per-page background effects to invitation landing page - (ed3ed47) - 0xdev
#### Tests
- add integration tests for per-post access control - (41f89dd) - 0xdev

- - -

## web-0.73.0 - 2026-03-28
#### Features
- (**effects**) add sky background effect with configurable options - (f332737) - 0xdev
- move invitation URL to /invite/ with base58 tokens - (c85cf02) - 0xdev
- wire per-page background effects to invitation landing page - (ed3ed47) - 0xdev
#### Bug Fixes
- (**web**) patch npm audit vulnerabilities in dev dependencies - (0812a73) - 0xdev

- - -

## 0.82.0 - 2026-03-28
### Package updates
- web bumped to web-0.73.0
- engine bumped to engine-0.71.0
### Global changes
#### Features
- (**ci**) publish container image to Codeberg registry on tag - (0d61d3a) - 0xdev
- (**effects**) add sky background effect with configurable options - (f332737) - 0xdev

- - -

## engine-0.70.1 - 2026-03-27
#### Bug Fixes
- (**engine**) remove rsa vulnerability by disabling sqlx default features - (ba7640c) - 0xdev
#### Miscellaneous Chores
- (**engine**) remove 6 unused dependencies - (2dc250a) - 0xdev

- - -

## 0.81.0 - 2026-03-27
### Package updates
- engine bumped to engine-0.70.1
### Global changes
#### Features
- add --test command to devrun.py - (f357cf9) - 0xdev
#### Bug Fixes
- (**engine**) remove rsa vulnerability by disabling sqlx default features - (ba7640c) - 0xdev
- CI audit runs from workspace root + restore release profile - (a851c2b) - 0xdev
- allow CDLA-Permissive-2.0 license in cargo-deny - (ef8162a) - 0xdev
- migrate woodpecker secrets to environment.from_secret - (65f5165) - 0xdev
#### Documentation
- add docker-compose for Sakka + MinIO deployment - (e024c63) - 0xdev

- - -

## web-0.72.0 - 2026-03-27
#### Features
- (**web**) MAC policy admin UI in Security settings - (a214432) - 0xdev
#### Bug Fixes
- (**web**) add zone icons + fix security tab icon - (1f1819e) - 0xdev
- (**web**) improve MAC security settings UX - (a130643) - 0xdev
#### Documentation
- add dual license files and README - (2f17e7a) - 0xdev

- - -

## engine-0.70.0 - 2026-03-27
#### Features
- (**engine**) MAC config save/load via settings API - (1b2ef87) - 0xdev
- (**engine**) enforce MAC policies across all auth paths - (39a70af) - 0xdev
- (**engine**) MAC config persistence in sakka-db - (3603185) - 0xdev
- (**engine**) MAC policy types and evaluator in sakka-auth - (eb44e05) - 0xdev
- (**engine**) add network zone classifier to sakka-auth - (4bd2b5e) - 0xdev
- (**engine**) per-page background effects for posts - (f34b6d6) - 0xdev
#### Tests
- (**engine**) MAC integration tests for login enforcement - (d9bee75) - 0xdev
#### Refactoring
- (**engine**) replace better-minify-js with oxc for JS minification - (8c2550f) - 0xdev
- (**engine**) extract sakka-auth crate from auth_core.rs - (dbf6b36) - 0xdev
#### Miscellaneous Chores
- unify workspace root to repo root - (ba54fbf) - 0xdev

- - -

## 0.80.0 - 2026-03-27
### Package updates
- engine bumped to engine-0.70.0
- web bumped to web-0.72.0
### Global changes
#### Refactoring
- (**engine**) replace better-minify-js with oxc for JS minification - (8c2550f) - 0xdev
#### Miscellaneous Chores
- unify workspace root to repo root - (ba54fbf) - 0xdev

- - -

## engine-0.69.1 - 2026-03-27
#### Bug Fixes
- (**engine**) validate OIDC id_token claims + add nonce - (37925d2) - 0xdev
- (**engine**) use constant-time comparison for TOTP verification - (4b7bf23) - 0xdev
#### Miscellaneous Chores
- (**engine**) add cargo-fuzz targets for security-critical paths - (6830871) - 0xdev

- - -

## 0.79.1 - 2026-03-27
### Package updates
- engine bumped to engine-0.69.1
### Global changes
#### Miscellaneous Chores
- (**engine**) add cargo-fuzz targets for security-critical paths - (6830871) - 0xdev
- add CycloneDX SBOM to release pipeline - (788b9a2) - 0xdev

- - -

## engine-0.69.0 - 2026-03-27
#### Features
- (**engine**) strip EXIF metadata + prevent polyglot files on upload - (ff057c8) - 0xdev
- (**engine**) per-account login backoff + API token hardening - (4336a84) - 0xdev
#### Miscellaneous Chores
- (**engine**) add cargo-audit to CI + panic=abort in release - (eab727b) - 0xdev

- - -

## 0.79.0 - 2026-03-27
### Package updates
- engine bumped to engine-0.69.0
### Global changes
#### Miscellaneous Chores
- (**engine**) add cargo-audit to CI + panic=abort in release - (eab727b) - 0xdev

- - -

## engine-0.68.0 - 2026-03-27
#### Features
- (**engine**) migrate password hashing from bcrypt to argon2id - (98b13c7) - 0xdev
- (**engine**) zero secrets in memory on drop via zeroize - (c9c1991) - 0xdev
- (**engine**) add HTML sanitization to Typst output via ammonia - (776ff23) - 0xdev
#### Documentation
- add dual license files and README - (2f17e7a) - 0xdev

- - -

## 0.78.0 - 2026-03-27
### Package updates
- engine bumped to engine-0.68.0
### Global changes
#### Documentation
- add dual license files and README - (2f17e7a) - 0xdev

- - -

## engine-0.67.1 - 2026-03-25
#### Bug Fixes
- (**engine**) accept localhost + 127.0.0.1 for passkey in dev mode - (1b9fc9e) - 0xdev
#### Miscellaneous Chores
- type-annotate devrun.py + normalize Cargo.toml versions - (3addcb2) - 0xdev

- - -

## 0.77.1 - 2026-03-25
### Package updates
- engine bumped to engine-0.67.1
### Global changes
#### Miscellaneous Chores
- type-annotate devrun.py + normalize Cargo.toml versions - (3addcb2) - 0xdev
- merge Dockerfile + Containerfile into one - (5863f16) - 0xdev

- - -

## engine-0.67.0 - 2026-03-25
#### Features
- (**media**) add dry-run mode and variant migration to backend migration - (ff516ff) - 0xdev
#### Performance Improvements
- (**engine**) low tier scalability fixes - (1c738aa) - 0xdev
- (**engine**) add in-memory session cache - (d118cad) - 0xdev
- (**engine**) medium tier scalability fixes - (e2864f9) - 0xdev
- (**engine**) high tier scalability fixes - (5e4da54) - 0xdev
- (**engine**) critical tier scalability fixes - (e1f133d) - 0xdev
#### Tests
- (**engine**) add low-tier scalability regression tests - (ac89513) - 0xdev
- (**engine**) add medium-tier scalability regression tests - (490832c) - 0xdev
- (**engine**) add high-tier scalability regression tests - (b36d7b3) - 0xdev
#### Refactoring
- (**engine**) wire OidcIdentityResolver as first IdentityResolver impl - (9e910bc) - 0xdev
- (**engine**) extract auth_core module for future sakka-auth crate - (7bd6482) - 0xdev

- - -

## web-0.71.0 - 2026-03-25
#### Features
- (**media**) add dry-run mode and variant migration to backend migration - (ff516ff) - 0xdev
#### Performance Improvements
- (**engine**) low tier scalability fixes - (1c738aa) - 0xdev
#### Refactoring
- (**web**) remove dead PostMediaPanel component - (a4c5a75) - 0xdev

- - -

## 0.77.0 - 2026-03-25
### Package updates
- web bumped to web-0.71.0
- engine bumped to engine-0.67.0
### Global changes
#### Miscellaneous Chores
- close supply chain security gaps - (b05c484) - 0xdev

- - -

## engine-0.66.0 - 2026-03-25
#### Features
- (**media**) add conversion settings UI in Media Settings - (460edf1) - 0xdev
- (**media**) add AVIF support, configurable conversion, video thumbnails - (3beb6bc) - 0xdev
#### Refactoring
- (**media**) modularize conversion pipeline into image/video/probe - (5eef610) - 0xdev

- - -

## web-0.70.0 - 2026-03-25
#### Features
- (**media**) add conversion settings UI in Media Settings - (460edf1) - 0xdev

- - -

## 0.76.0 - 2026-03-25
### Package updates
- web bumped to web-0.70.0
- engine bumped to engine-0.66.0
### Global changes

- - -

## web-0.69.0 - 2026-03-25
#### Features
- add per-backend stats to media stats endpoint - (ccac511) - 0xdev
#### Tests
- expand property-based tests across backend and frontend - (48caeb0) - 0xdev
- property-based tests for permissions, search index, and data table - (1925394) - 0xdev
#### Refactoring
- standardize duplicated UI patterns into shared components - (ba1d3dc) - 0xdev
#### Miscellaneous Chores
- fix all clippy and stylelint warnings - (facaf3c) - 0xdev
- add stylelint and fix all CSS warnings - (8baf109) - 0xdev
- add workspace lint rules and fix all clippy warnings - (55828cb) - 0xdev

- - -

## engine-0.65.0 - 2026-03-25
#### Features
- pre-compress static assets with Brotli and Gzip - (5110124) - 0xdev
- add per-backend stats to media stats endpoint - (ccac511) - 0xdev
- add CSS utility class layer - (143e33e) - 0xdev
#### Miscellaneous Chores
- add release profile for smaller binary - (814d725) - 0xdev

- - -

## 0.75.0 - 2026-03-25
### Package updates
- engine bumped to engine-0.65.0
- web bumped to web-0.69.0
### Global changes
#### Features
- add CSS utility class layer - (143e33e) - 0xdev
#### Miscellaneous Chores
- improve dev scripts with argparse and type hints - (4407e46) - 0xdev

- - -

## engine-0.64.0 - 2026-03-25
#### Features
- wire up filter counts on note tag chips - (f03fc58) - 0xdev
#### Performance Improvements
- (**engine**) add HTML cache headers and skip wikilink no-ops - (a595844) - 0xdev
- (**engine**) cache crawler checks, add DB indexes, add log retention - (87ca76f) - 0xdev
#### Tests
- (**engine**) add regression tests for global API token browser UA rejection - (ff2360b) - 0xdev
- add proptests to sakka-security and sakka-analytics - (a3c6df5) - 0xdev
- expand property-based tests across backend and frontend - (48caeb0) - 0xdev
- property-based tests for permissions, search index, and data table - (1925394) - 0xdev
#### Refactoring
- remove dead CSS and style native accordion - (56cf836) - 0xdev
- modernize reader CSS with @layer and native nesting - (8d710d7) - 0xdev
- replace hardcoded border-radius with CSS tokens in reader CSS - (08d5b23) - 0xdev
- standardize duplicated UI patterns into shared components - (ba1d3dc) - 0xdev
#### Miscellaneous Chores
- fix all clippy and stylelint warnings - (facaf3c) - 0xdev
- add stylelint and fix all CSS warnings - (8baf109) - 0xdev
- add workspace lint rules and fix all clippy warnings - (55828cb) - 0xdev
- add proptest regression file for parse_hex_color unicode fix - (8d91fe4) - 0xdev

- - -

## 0.74.0 - 2026-03-25
### Package updates
- engine bumped to engine-0.64.0
### Global changes
#### Miscellaneous Chores
- add dead CSS scanner script - (5aa1796) - 0xdev

- - -

## engine-0.63.1 - 2026-03-24
#### Bug Fixes
- (**engine**) enforce space write permissions on post and category mutations - (f0406d6) - 0xdev
#### Tests
- regression tests proving space permission bypass is exploitable - (0367695) - 0xdev

- - -

## 0.73.1 - 2026-03-24
### Package updates
- engine bumped to engine-0.63.1
### Global changes

- - -

## engine-0.63.0 - 2026-03-24
#### Features
- unified search with content type badges and category context - (31325a2) - 0xdev
- Simple Icons contact icon system with auto-detect - (12e97ee) - 0xdev
- unified page controls — reader settings + admin bar in one FAB - (396d6db) - 0xdev
#### Bug Fixes
- broken MediaSettings.vue + devrun build gate + minifier guard - (89417ad) - 0xdev
- build.rs watches scaffold recursively for file changes - (9cc5c9b) - 0xdev
#### Refactoring
- replace emoji icons with curated icon set on contacts page - (2592891) - 0xdev

- - -

## web-0.68.0 - 2026-03-24
#### Features
- unified search with content type badges and category context - (31325a2) - 0xdev
- Simple Icons contact icon system with auto-detect - (12e97ee) - 0xdev
#### Bug Fixes
- missing icons for Integrations tab and Compare component - (2916125) - 0xdev
- admin sidebar overflows on small viewports - (e6f3941) - 0xdev
- broken MediaSettings.vue + devrun build gate + minifier guard - (89417ad) - 0xdev
#### Refactoring
- redesign contacts page with standard UI components - (c076ecb) - 0xdev
- replace emoji icons with curated icon set on contacts page - (2592891) - 0xdev
- migrate Trash page to DataTable - (0038c4d) - 0xdev
- migrate Audit Log and Users pages to DataTable - (32c65ba) - 0xdev

- - -

## 0.73.0 - 2026-03-24
### Package updates
- web bumped to web-0.68.0
- engine bumped to engine-0.63.0
### Global changes
#### Features
- devrun.py --clean command for stale build artifacts - (73be93e) - 0xdev
#### Bug Fixes
- broken MediaSettings.vue + devrun build gate + minifier guard - (89417ad) - 0xdev

- - -

## web-0.67.0 - 2026-03-24
#### Features
- (**web**) honeypot trapped IPs + space permissions UI + E2E tests - (7c2e25f) - 0xdev
- (**web**) Users page + Audit Log page + E2E tests - (7b34db5) - 0xdev
- (**web**) invitation editing + identity validation on register - (77cc072) - 0xdev
- (**web**) sticky cutout sections for homepage - (85069a3) - 0xdev
- (**web**) lava custom color picker + WebGL availability warning - (760cc2d) - 0xdev
- GetIPIntel provider for ML-based proxy/VPN detection - (29c2965) - 0xdev
#### Bug Fixes
- (**web**) type-safe error handling, timer cleanup, dead code removal - (753bf36) - 0xdev
- (**web**) proxy /static/ to backend in dev mode - (712cb94) - 0xdev
#### Tests
- (**e2e**) update admin bar tests for reader-first architecture - (988c3ef) - 0xdev
- (**e2e**) profile, git sync, license picker, registration, media - (4afad26) - 0xdev
- (**web**) lava custom colors, WebGL detection, canClear guard - (b8c7eeb) - 0xdev
- reader/admin unified system — 16 vitest + 15 E2E - (502709b) - 0xdev
- regression tests for security fixes + CSS/API edge cases - (892736e) - 0xdev
#### Miscellaneous Chores
- remove admin_bar_style CMS setting + reader_settings.html partial - (41841b6) - 0xdev

- - -

## engine-0.62.0 - 2026-03-24
#### Features
- (**web**) invitation editing + identity validation on register - (77cc072) - 0xdev
- (**web**) sticky cutout sections for homepage - (85069a3) - 0xdev
- GetIPIntel provider for ML-based proxy/VPN detection - (29c2965) - 0xdev
#### Bug Fixes
- standalone admin button on pages without reader popover - (ace62de) - 0xdev
- clear stale auth token on 401 from /api/auth/me - (afd6c42) - 0xdev
- reject global API token from browser User-Agents - (500211e) - 0xdev
#### Tests
- regression tests for security fixes + CSS/API edge cases - (892736e) - 0xdev
#### Refactoring
- (**backend**) apply clippy auto-fixes across engine crates - (07b9279) - 0xdev
- unified reader button with float/bar mode + admin injection - (a4addf5) - 0xdev
- reader button always visible, admin controls injected on auth - (1c5f777) - 0xdev
#### Miscellaneous Chores
- remove admin_bar_style CMS setting + reader_settings.html partial - (41841b6) - 0xdev

- - -

## 0.72.0 - 2026-03-24
### Package updates
- engine bumped to engine-0.62.0
- web bumped to web-0.67.0
### Global changes
#### Features
- (**web**) lava custom color picker + WebGL availability warning - (760cc2d) - 0xdev
#### Tests
- regression tests for security fixes + CSS/API edge cases - (892736e) - 0xdev
#### Miscellaneous Chores
- (**ci**) add npm audit to Woodpecker pipeline - (7bf7c6e) - 0xdev
- update Dockerfile — Rust 1.89 + monitor feature flag - (9b1f047) - 0xdev
- pin Rust toolchain to 1.86 - (cf3a341) - 0xdev

- - -

## web-0.66.0 - 2026-03-23
#### Features
- (**web**) film filter preset dropdown on grain decoration layer - (c85c6c7) - 0xdev
- (**web**) firewall connection log, block-to-allow, country column - (d7ff75a) - 0xdev
#### Bug Fixes
- (**web**) background panel tab memory + min-one-active guard - (05c4122) - 0xdev
- (**web**) simplify theme creation dialog - (d112bb3) - 0xdev

- - -

## engine-0.61.0 - 2026-03-23
#### Features
- (**web**) film filter preset dropdown on grain decoration layer - (c85c6c7) - 0xdev
- (**web**) firewall connection log, block-to-allow, country column - (d7ff75a) - 0xdev

- - -

## 0.71.0 - 2026-03-23
### Package updates
- engine bumped to engine-0.61.0
- web bumped to web-0.66.0
### Global changes

- - -

## web-0.65.0 - 2026-03-23
#### Features
- (**web**) single/layer mode toggle + effect preview fix - (f3c7f9e) - 0xdev
- grain as decoration layer + film filter + crush blacks - (270fbbe) - 0xdev
#### Bug Fixes
- (**effects**) grain overlay mode + lava fallback + CSP cleanup - (e09c6d5) - 0xdev

- - -

## engine-0.60.0 - 2026-03-23
#### Features
- grain as decoration layer + film filter + crush blacks - (270fbbe) - 0xdev
#### Bug Fixes
- (**effects**) grain overlay mode + lava fallback + CSP cleanup - (e09c6d5) - 0xdev
#### Refactoring
- (**engine**) extract sakka-security crate - (dea9744) - 0xdev

- - -

## 0.70.0 - 2026-03-23
### Package updates
- engine bumped to engine-0.60.0
- web bumped to web-0.65.0
### Global changes
#### Features
- grain as decoration layer + film filter + crush blacks - (270fbbe) - 0xdev
#### Bug Fixes
- (**effects**) grain overlay mode + lava fallback + CSP cleanup - (e09c6d5) - 0xdev
#### Miscellaneous Chores
- pre-commit hook to block private key commits - (16c45fe) - 0xdev
- add real minisign public key for release verification - (88cc7ea) - 0xdev
- gitignore minisign.key at all depths - (0b77e93) - 0xdev
- add minisign release signing + SECURITY.md - (c4a647f) - 0xdev
- Woodpecker CI pipeline + signed release checksums - (d228f36) - 0xdev

- - -

## web-0.64.0 - 2026-03-23
#### Features
- (**engine**) Tor exit node blocking + independent Tor/VPN toggles - (ef720c6) - 0xdev
- (**web**) integrations settings + firewall manual overrides - (97ed83d) - 0xdev
- (**web**) firewall page with modular provider discovery - (970201f) - 0xdev
#### Tests
- firewall overrides, geo filter, integrations E2E - (911f24c) - 0xdev

- - -

## engine-0.59.0 - 2026-03-23
#### Features
- (**engine**) GeoIP country blocking via DB-IP Lite MMDB - (42ecb5b) - 0xdev
- (**engine**) VPN/datacenter blocking via X4BNet lists - (3e78713) - 0xdev
- (**engine**) allow/blocklist CRUD API endpoints - (641537b) - 0xdev
- (**engine**) wire firewall.sqlite into request middleware - (ee874d3) - 0xdev
- (**engine**) firewall.sqlite with allow/blocklist + CIDR matching - (73bcb62) - 0xdev
- (**engine**) firewall block log + dashboard API - (6acd4b5) - 0xdev
- (**engine**) Tor exit node blocking + independent Tor/VPN toggles - (ef720c6) - 0xdev
- (**web**) integrations settings + firewall manual overrides - (97ed83d) - 0xdev
- (**web**) firewall page with modular provider discovery - (970201f) - 0xdev

- - -

## 0.69.0 - 2026-03-23
### Package updates
- engine bumped to engine-0.59.0
- web bumped to web-0.64.0
### Global changes

- - -

## web-0.63.0 - 2026-03-22
#### Features
- (**engine**) wire IP reputation into request middleware + settings - (dce590f) - 0xdev
#### Refactoring
- (**web**) replace remaining raw sliders with RangeSlider - (52d8817) - 0xdev

- - -

## engine-0.58.0 - 2026-03-22
#### Features
- (**engine**) wire IP reputation into request middleware + settings - (dce590f) - 0xdev
- (**engine**) IP reputation system with AbuseIPDB + CrowdSec providers - (bb35b10) - 0xdev
#### Miscellaneous Chores
- (**engine**) add rquickjs dependency for plugin runtime - (b2eeee3) - 0xdev

- - -

## 0.68.0 - 2026-03-22
### Package updates
- engine bumped to engine-0.58.0
- web bumped to web-0.63.0
### Global changes

- - -

## web-0.62.0 - 2026-03-22
#### Features
- (**web**) card + effect preset system in Body panel - (8488921) - 0xdev
#### Bug Fixes
- (**web**) remove sticky snap behavior from RangeSlider - (5fea7b7) - 0xdev
#### Refactoring
- (**web**) same-origin preview iframe via echo endpoint - (1f35b65) - 0xdev

- - -

## engine-0.57.0 - 2026-03-22
#### Features
- (**engine**) preview HTML echo endpoint for same-origin iframe - (e27a39d) - 0xdev

- - -

## 0.67.0 - 2026-03-22
### Package updates
- engine bumped to engine-0.57.0
- web bumped to web-0.62.0
### Global changes

- - -

## engine-0.56.0 - 2026-03-22
#### Features
- (**engine**) decoration layers backend + runtime rendering - (9535c31) - 0xdev
- (**web**) background image controls + effect coexistence - (c0c1273) - 0xdev

- - -

## web-0.61.0 - 2026-03-22
#### Features
- (**web**) decoration panel with multi-layer image system - (182e4b1) - 0xdev
- (**web**) background image controls + effect coexistence - (c0c1273) - 0xdev
#### Tests
- (**web**) bg image controls + decoration layer tests - (621a3f4) - 0xdev
- double-buffer preview + decoration panel E2E - (baf234a) - 0xdev
#### Refactoring
- (**web**) RangeSlider component with snaps + references - (93f96d1) - 0xdev
- (**web**) double-buffer preview + CSS injection for live updates - (74b8839) - 0xdev

- - -

## 0.66.0 - 2026-03-22
### Package updates
- web bumped to web-0.61.0
- engine bumped to engine-0.56.0
### Global changes

- - -

## web-0.60.0 - 2026-03-22
#### Features
- (**web**) persist card style to backend settings - (a85e57d) - 0xdev
- (**web**) card style selector in Body panel for auth pages - (6a37e5a) - 0xdev
#### Tests
- (**web**) card style integration tests - (c8ddb93) - 0xdev

- - -

## 0.65.0 - 2026-03-22
### Package updates
- web bumped to web-0.60.0
### Global changes

- - -

## engine-0.55.0 - 2026-03-22
#### Features
- (**effects**) starfield light mode — dark dots on light backgrounds - (c9b39b8) - 0xdev
- add sakka-cards package — headless card templates - (fd574c1) - 0xdev

- - -

## web-0.59.0 - 2026-03-22
#### Features
- (**effects**) starfield light mode — dark dots on light backgrounds - (c9b39b8) - 0xdev
- (**web**) auth card uses theme variables — works in light and dark mode - (cd6d0bb) - 0xdev

- - -

## 0.64.0 - 2026-03-22
### Package updates
- web bumped to web-0.59.0
- engine bumped to engine-0.55.0
### Global changes
#### Features
- (**effects**) starfield light mode — dark dots on light backgrounds - (c9b39b8) - 0xdev
- add sakka-cards package — headless card templates - (fd574c1) - 0xdev

- - -

## web-0.58.0 - 2026-03-22
#### Features
- (**web**) hide irrelevant controls for auth page scopes - (ad06121) - 0xdev
#### Refactoring
- (**web**) improve theme editor toolbar layout - (407a437) - 0xdev
- (**web**) use SearchSelect for page scope selector in toolbar - (435bfe0) - 0xdev

- - -

## 0.63.0 - 2026-03-22
### Package updates
- web bumped to web-0.58.0
### Global changes

- - -

## web-0.57.0 - 2026-03-22
#### Features
- (**web**) preview tabs filter by page scope - (e1f7b7e) - 0xdev
- (**web**) add Login, Register, and Invitation preview tabs - (36c11cc) - 0xdev
#### Bug Fixes
- (**web**) content width toggle now works in theme preview - (737a477) - 0xdev
- (**web**) selecting None in effect dropdown returns to solid mode - (b351ced) - 0xdev
- (**web**) background image applies to both light and dark modes - (6261d4c) - 0xdev
- (**web**) background panel no longer resets preview tab - (1302d2f) - 0xdev
#### Tests
- (**web**) preview tab filtering by page scope - (6b761de) - 0xdev

- - -

## 0.62.0 - 2026-03-22
### Package updates
- web bumped to web-0.57.0
### Global changes

- - -

## engine-0.54.0 - 2026-03-22
#### Features
- (**web**) all effects configurable in theme editor with live preview - (c5c1334) - 0xdev
#### Bug Fixes
- theme editor crash on page scope switch + CORS for dev mode - (f420e6d) - 0xdev

- - -

## web-0.56.0 - 2026-03-22
#### Features
- (**web**) all effects configurable in theme editor with live preview - (c5c1334) - 0xdev
#### Bug Fixes
- theme editor crash on page scope switch + CORS for dev mode - (f420e6d) - 0xdev

- - -

## 0.61.0 - 2026-03-22
### Package updates
- web bumped to web-0.56.0
- engine bumped to engine-0.54.0
### Global changes

- - -

## engine-0.53.0 - 2026-03-22
#### Features
- (**effects**) port starfield effect from backgrounds.js to sakka-effects - (a4dbec7) - 0xdev
- per-page bg effects backend — settings, builder injection, login theme API - (03435cc) - 0xdev
- public invitation landing page with sakka-effects backgrounds - (7db7022) - 0xdev
#### Bug Fixes
- rename backgrounds.js to backgrounds.min.js - (1ea6b1e) - 0xdev
#### Refactoring
- replace backgrounds.js with sakka-effects IIFE bundle - (b5de6e4) - 0xdev

- - -

## web-0.55.0 - 2026-03-22
#### Features
- (**effects**) port starfield effect from backgrounds.js to sakka-effects - (a4dbec7) - 0xdev
- (**web**) login and register pages render theme background effects - (41a871e) - 0xdev
- (**web**) per-page background overrides in theme editor - (985de83) - 0xdev
- (**web**) invitation detail panel — click row to view full details - (d115a27) - 0xdev
- (**web**) merge WikiTree into PostTable as tree mode - (f455d8c) - 0xdev
- (**web**) add parent page field to editor for wiki hierarchy - (6201e93) - 0xdev
- per-page bg effects backend — settings, builder injection, login theme API - (03435cc) - 0xdev
- public invitation landing page with sakka-effects backgrounds - (7db7022) - 0xdev

- - -

## 0.60.0 - 2026-03-22
### Package updates
- web bumped to web-0.55.0
- engine bumped to engine-0.53.0
### Global changes
#### Features
- (**effects**) port starfield effect from backgrounds.js to sakka-effects - (a4dbec7) - 0xdev
#### Refactoring
- replace backgrounds.js with sakka-effects IIFE bundle - (b5de6e4) - 0xdev

- - -

## web-0.54.0 - 2026-03-21
#### Features
- (**web**) dropdown multi-select mode, trigger icon swap, icon tint - (7851d1e) - 0xdev
- (**web**) redesign filter bar + floating bulk action bar - (763c4cd) - 0xdev
- (**web**) floating bulk action bar — no layout shift on selection - (f77ad66) - 0xdev
#### Bug Fixes
- (**web**) improve FilterPill visibility and pills row spacing - (2e76e97) - 0xdev
- (**web**) filter bar spacing and layout polish - (fa48831) - 0xdev
- (**web**) apply ring-1 border fix to SearchSelect, FilterBar, Tags button - (a3dcf7a) - 0xdev
- (**web**) replace border with ring-1 in input-base and btn-secondary - (2767c61) - 0xdev
#### Refactoring
- (**web**) add select-trigger UnoCSS shortcuts - (1062c5e) - 0xdev
- (**web**) redesign SearchSelect and move to ui/ - (c5a6727) - 0xdev
- (**web**) extract FilterBar and FilterPill as reusable UI components - (f8d9f1b) - 0xdev

- - -

## 0.59.0 - 2026-03-22
### Package updates
- web bumped to web-0.54.0
### Global changes

- - -

## web-0.53.1 - 2026-03-21
#### Bug Fixes
- (**web**) tab-btn hover underline not showing due to border-none override - (e539d25) - 0xdev
#### Refactoring
- (**web**) use tab-btn for delivery type selector in invitations - (08725bc) - 0xdev

- - -

## 0.58.1 - 2026-03-21
### Package updates
- web bumped to web-0.53.1
### Global changes

- - -

## web-0.53.0 - 2026-03-21
#### Features
- (**web**) standardize tab component as UnoCSS shortcuts - (4fb0535) - 0xdev
- (**web**) wire DataTable into invitations page with search + sorting - (b8ac6d4) - 0xdev
- (**web**) add DataTable composable + component, split-panel invitations page - (76e786e) - 0xdev
#### Refactoring
- rename lava2d→camouflage, lava3d→lava, add theme API + DisclosureSection - (9d0d685) - 0xdev

- - -

## engine-0.52.0 - 2026-03-21
#### Features
- wire public invitation landing endpoint GET /api/invite/:token - (a2de504) - 0xdev

- - -

## 0.58.0 - 2026-03-21
### Package updates
- engine bumped to engine-0.52.0
- web bumped to web-0.53.0
### Global changes

- - -

## engine-0.51.0 - 2026-03-21
#### Features
- (**db**) invitation v2 — identity-based, scoped access, multi-use, themes - (d610e5c) - 0xdev
#### Bug Fixes
- wire invitation-themes route to API router - (ba24d9e) - 0xdev
#### Refactoring
- rename lava2d→camouflage, lava3d→lava, add theme API + DisclosureSection - (9d0d685) - 0xdev

- - -

## 0.57.0 - 2026-03-21
### Package updates
- engine bumped to engine-0.51.0
### Global changes
#### Refactoring
- rename lava2d→camouflage, lava3d→lava, add theme API + DisclosureSection - (9d0d685) - 0xdev

- - -

## engine-0.50.0 - 2026-03-21
#### Features
- (**db**) add spaces and categories tables with full CRUD - (b5bbd80) - 0xdev
- (**web**) Body panel with content width mode and rounded edges - (f4d5b23) - 0xdev
- (**web**) add Body panel, move content-bg to content-wrap - (c21bbd5) - 0xdev
- content graph and builder read space/category from DB - (754741e) - 0xdev
- migrate space/category API handlers to DB, add TOML ingestion - (91c6eaf) - 0xdev
- add sakka-monitor crate for error reporting + /api/health endpoint - (4f5d6f2) - 0xdev
- add figure style component editor with 5 visual treatments - (1e98def) - 0xdev
- add site logo branding to header with position, size, and title toggle - (78191dc) - 0xdev
#### Refactoring
- (**web**) preview toolbar contained toggle, persisted rounded edges, no-flash visibility - (fa47c93) - 0xdev
- (**web**) make Body panel Full/Contained a preview-only toggle - (defd20e) - 0xdev
- add page-bg background layer architecture - (b64c549) - 0xdev

- - -

## web-0.52.0 - 2026-03-21
#### Features
- (**web**) add code folding to editor (foldGutter + foldKeymap) - (62b77d8) - 0xdev
- (**web**) multi-select category filter on posts table - (eff6747) - 0xdev
- (**web**) split Sections into Header/Footer panels, custom body icon - (06695c1) - 0xdev
- (**web**) Body panel with content width mode and rounded edges - (f4d5b23) - 0xdev
- (**web**) add Body panel, move content-bg to content-wrap - (c21bbd5) - 0xdev
- (**web**) add per-field reset button for sticky nav toggle - (63b3dd4) - 0xdev
- (**web**) visual gradient editor with draggable stops and reset - (143a1c5) - 0xdev
- (**web**) resizable side panel and slide animation for UiEditor - (9e54979) - 0xdev
- (**web**) add UiEditor bottom panel and CssUnitInput component - (1734379) - 0xdev
- add figure style component editor with 5 visual treatments - (1e98def) - 0xdev
- add site logo branding to header with position, size, and title toggle - (78191dc) - 0xdev
#### Bug Fixes
- (**web**) use BACKEND const for logo preview src in template - (0e59386) - 0xdev
#### Performance Improvements
- (**web**) split vendor chunks for CodeMirror, LSP, and vue-color - (1adc201) - 0xdev
#### Refactoring
- (**web**) unify MediaPickerModal to use MediaBrowser internally - (9a0f519) - 0xdev
- (**web**) preview toolbar contained toggle, persisted rounded edges, no-flash visibility - (fa47c93) - 0xdev
- (**web**) make Body panel Full/Contained a preview-only toggle - (defd20e) - 0xdev
- (**web**) consolidate background controls into BackgroundPanel - (3171961) - 0xdev
- (**web**) UiEditor single-group toggle, provide/inject, bottom panel collapse - (395eeed) - 0xdev
- add page-bg background layer architecture - (b64c549) - 0xdev

- - -

## 0.56.0 - 2026-03-21
### Package updates
- web bumped to web-0.52.0
- engine bumped to engine-0.50.0
### Global changes
#### Features
- add sakka-effects library for animated background effects - (45fbdf5) - 0xdev

- - -

## web-0.51.0 - 2026-03-20
#### Features
- add custom navigation and split home editor into Header/Content/Footer tabs - (a1218ef) - 0xdev

- - -

## engine-0.49.0 - 2026-03-20
#### Features
- add custom navigation and split home editor into Header/Content/Footer tabs - (a1218ef) - 0xdev

- - -

## 0.55.0 - 2026-03-20
### Package updates
- engine bumped to engine-0.49.0
- web bumped to web-0.51.0
### Global changes

- - -

## engine-0.48.0 - 2026-03-20
#### Features
- add sakka-analytics crate for opt-in visitor analytics - (3384001) - 0xdev

- - -

## 0.54.0 - 2026-03-20
### Package updates
- engine bumped to engine-0.48.0
### Global changes
#### Features
- add sakka-analytics crate for opt-in visitor analytics - (3384001) - 0xdev

- - -

## web-0.50.0 - 2026-03-20
#### Features
- add contacts page with linktree-style layout - (badb392) - 0xdev
- add media migration tool for cross-backend file transfer - (a09672c) - 0xdev

- - -

## engine-0.47.0 - 2026-03-20
#### Features
- add contacts page with linktree-style layout - (badb392) - 0xdev
- add media migration tool for cross-backend file transfer - (a09672c) - 0xdev

- - -

## 0.53.0 - 2026-03-20
### Package updates
- engine bumped to engine-0.47.0
- web bumped to web-0.50.0
### Global changes
#### Miscellaneous Chores
- add Dockerfile with S3 and CJXL build args - (2176c98) - 0xdev

- - -

## web-0.49.0 - 2026-03-20
#### Features
- add license footer and badge display toggles - (111b6ef) - 0xdev
#### Refactoring
- (**web**) reorganize settings from 7 tabs to 4 + 2 standalone pages - (0cb235a) - 0xdev

- - -

## engine-0.46.0 - 2026-03-20
#### Features
- add license footer and badge display toggles - (111b6ef) - 0xdev

- - -

## 0.52.0 - 2026-03-20
### Package updates
- engine bumped to engine-0.46.0
- web bumped to web-0.49.0
### Global changes

- - -

## web-0.48.0 - 2026-03-19
#### Features
- (**web**) add category headers and inline filter to theme editor - (d3ddf76) - 0xdev
- (**web**) add header/body/footer visibility toggles to FixturePreview - (142749c) - 0xdev
- (**web**) add per-field reset button in theme editor - (7446261) - 0xdev
- (**web**) add Effects panel and Background tabs to theme editor - (72414e1) - 0xdev
- wire homepage background effect config through builder - (2074d92) - 0xdev
- replace custom CSS/JS textareas with snippet gallery - (ade59ba) - 0xdev
- add custom CSS and custom JS fields - (8f06742) - 0xdev
#### Bug Fixes
- (**web**) prevent color picker disappearing on var() value reset - (0a68a47) - 0xdev
- (**web**) resolve var() references in theme editor color picker - (ab66d24) - 0xdev
- starfield canvas rendering, layering, and coverage UI - (8338423) - 0xdev
#### Refactoring
- (**web**) redesign UiEditor to VS Code activity bar layout - (7c479c5) - 0xdev
- (**web**) move custom CSS/JS to dedicated Custom Code settings tab - (65bb836) - 0xdev

- - -

## engine-0.45.0 - 2026-03-19
#### Features
- wire homepage background effect config through builder - (2074d92) - 0xdev
- add canvas starfield background renderer - (06cf153) - 0xdev
- replace custom CSS/JS textareas with snippet gallery - (ade59ba) - 0xdev
- add full_bleed, background_image, background_color section props - (710a290) - 0xdev
- add custom CSS and custom JS fields - (8f06742) - 0xdev
- add scroll-reveal animations to default theme - (4cdd57a) - 0xdev
#### Bug Fixes
- starfield canvas rendering, layering, and coverage UI - (8338423) - 0xdev
- scaffold extraction flattened subdirectory files into root - (f6c0a67) - 0xdev

- - -

## 0.51.0 - 2026-03-20
### Package updates
- engine bumped to engine-0.45.0
- web bumped to web-0.48.0
### Global changes

- - -

## web-0.47.1 - 2026-03-19
#### Bug Fixes
- (**web**) use DOM injection for layout preview instead of blob re-render - (2275f33) - 0xdev

- - -

## 0.50.1 - 2026-03-19
### Package updates
- web bumped to web-0.47.1
### Global changes

- - -

## web-0.47.0 - 2026-03-19
#### Features
- (**web**) replace seed color input with ChromePicker - (431b88c) - 0xdev
- (**web**) wire ThemeEditorPage to FixturePreview - (cddf2f6) - 0xdev
- (**web**) add FixturePreview component with sample content - (1ab49c0) - 0xdev
#### Bug Fixes
- (**web**) proxy all non-SPA requests to backend in dev mode - (7fe4f5a) - 0xdev
- (**web**) proxy layout page preview and hide admin bar - (6154172) - 0xdev
- (**web**) proxy theme editor preview and hide admin bar - (de302d6) - 0xdev
#### Refactoring
- (**web**) extract proxy preview into composable and component - (33ebdd4) - 0xdev
- (**web**) move theme creation to modal - (a3628f9) - 0xdev

- - -

## 0.50.0 - 2026-03-19
### Package updates
- web bumped to web-0.47.0
### Global changes

- - -

## engine-0.44.0 - 2026-03-18
#### Features
- (**engine**) support theme type on creation (homepage/content/full) - (21ef718) - 0xdev
- (**engine**) add homepage_theme setting independent of default_theme - (4c58f59) - 0xdev

- - -

## web-0.46.0 - 2026-03-18
#### Features
- (**web**) redesign themes page with type selection and cleaner cards - (1653b80) - 0xdev
- (**web**) add homepage theme selector to site settings - (6700e0a) - 0xdev
- (**web**) live client-side preview for home sections editor - (d67d953) - 0xdev

- - -

## 0.49.0 - 2026-03-19
### Package updates
- web bumped to web-0.46.0
- engine bumped to engine-0.44.0
### Global changes

- - -

## engine-0.43.0 - 2026-03-18
#### Features
- (**engine**) make default theme immutable and self-restoring - (efc8aee) - 0xdev
- (**engine**) add homepage preview endpoint and template override - (2dc8901) - 0xdev
#### Bug Fixes
- hide admin bar inside iframes - (eaf2997) - 0xdev

- - -

## web-0.45.0 - 2026-03-18
#### Features
- (**web**) redesign home sections editor with live preview - (24e8103) - 0xdev
- (**web**) redesign media page with collapsible storage and toolbar - (d75e9b1) - 0xdev
#### Bug Fixes
- (**web**) remove duplicate file count from storage summary - (3b0c157) - 0xdev
#### Refactoring
- (**web**) use icon-btn for editor overflow menu button - (25e5ce4) - 0xdev
- (**web**) replace StorageWidget with per-space sizes in tabs - (1f9086a) - 0xdev
- (**web**) use icon-btn shortcut in editor toolbar - (4a4b409) - 0xdev

- - -

## 0.48.0 - 2026-03-18
### Package updates
- web bumped to web-0.45.0
- engine bumped to engine-0.43.0
### Global changes
#### Miscellaneous Chores
- gitignore preview testbed - (3b8a518) - 0xdev

- - -

## engine-0.42.0 - 2026-03-18
#### Features
- (**db**) add backend column to media table - (f56564b) - 0xdev
- wire multi-backend media into AppState and API handlers - (599773c) - 0xdev
- add BackendConfig and multi-backend media config support - (39afee3) - 0xdev

- - -

## web-0.44.0 - 2026-03-18
#### Features
- (**web**) multi-backend media settings and upload UI - (c1de46a) - 0xdev

- - -

## 0.47.0 - 2026-03-18
### Package updates
- web bumped to web-0.44.0
- engine bumped to engine-0.42.0
### Global changes

- - -

## engine-0.41.0 - 2026-03-18
#### Features
- reusable StorageWidget with disk usage, toggles, and filtering - (8892b67) - 0xdev

- - -

## web-0.43.0 - 2026-03-18
#### Features
- reusable StorageWidget with disk usage, toggles, and filtering - (8892b67) - 0xdev

- - -

## 0.46.0 - 2026-03-18
### Package updates
- web bumped to web-0.43.0
- engine bumped to engine-0.41.0
### Global changes

- - -

## web-0.42.0 - 2026-03-18
#### Features
- (**web**) redesign themes page with card grid layout - (cef8791) - 0xdev
#### Bug Fixes
- (**web**) proxy /static to backend in dev mode - (31f4de9) - 0xdev
- (**web**) remove focus outline on Library page tab buttons - (84fe3b0) - 0xdev

- - -

## 0.45.0 - 2026-03-18
### Package updates
- web bumped to web-0.42.0
### Global changes

- - -

## web-0.41.0 - 2026-03-18
#### Features
- (**web**) custom icons for block mode, pan mode, and metadata toggle - (ec2c15e) - 0xdev
- (**web**) collapsible metadata fields in editor toolbar - (f88be03) - 0xdev
- posts table column visibility + last modified column - (91f9dc9) - 0xdev
#### Bug Fixes
- (**web**) reduce title column width from 40% to 30% - (bc9b6e9) - 0xdev
- (**web**) unify type filter dropdown to use SearchSelect - (ea8a10a) - 0xdev
- posts table Modified column + rename Date→Published - (7e56ec4) - 0xdev
#### Tests
- (**web**) E2E tests for block drag-to-reorder - (ba4cabf) - 0xdev

- - -

## engine-0.40.0 - 2026-03-18
#### Features
- posts table column visibility + last modified column - (91f9dc9) - 0xdev
#### Bug Fixes
- posts table Modified column + rename Date→Published - (7e56ec4) - 0xdev
#### Tests
- (**web**) regression tests for session fixes - (ff2753e) - 0xdev

- - -

## 0.44.0 - 2026-03-18
### Package updates
- engine bumped to engine-0.40.0
- web bumped to web-0.41.0
### Global changes

- - -

## web-0.40.0 - 2026-03-17
#### Features
- (**web**) drag-to-reorder blocks in editor preview - (413fddb) - 0xdev
#### Bug Fixes
- (**web**) stable tooltip width across tab switches - (b377307) - 0xdev
#### Tests
- (**web**) regression tests for session fixes - (ff2753e) - 0xdev
- (**web**) regression tests for session fixes - (70c3afe) - 0xdev
#### Refactoring
- (**web**) rename preview modes to pan/block - (2649134) - 0xdev

- - -

## 0.43.0 - 2026-03-18
### Package updates
- web bumped to web-0.40.0
### Global changes

- - -

## engine-0.39.1 - 2026-03-17
#### Bug Fixes
- (**engine**) LSP stub without html.elem for proper tinymist diagnostics - (60c1d5e) - 0xdev

- - -

## web-0.39.0 - 2026-03-17
#### Features
- (**web**) tabbed LSP hover tooltip with sticky signature - (dbb4504) - 0xdev
#### Bug Fixes
- (**web**) restore hover tooltip rendering + param completion patching - (dd05e47) - 0xdev
- (**web**) sakka function param value completions alongside LSP - (83f4610) - 0xdev
- (**web**) strip LSP snippet placeholders from autocomplete insertions - (e60c232) - 0xdev

- - -

## 0.42.0 - 2026-03-17
### Package updates
- web bumped to web-0.39.0
- engine bumped to engine-0.39.1
### Global changes

- - -

## web-0.38.0 - 2026-03-17
#### Features
- (**engine**) add spoiler "redacted" style + rename "black" to "block" - (8f7ea67) - 0xdev
- (**web**) inline slug editing + hide LocationBlock for existing posts - (135f5d8) - 0xdev
- (**web**) address-bar breadcrumb with clickable navigation - (95899b5) - 0xdev
#### Bug Fixes
- (**web**) inject SVG pixelate filters into preview shadow DOM - (ac12b68) - 0xdev

- - -

## engine-0.39.0 - 2026-03-17
#### Features
- (**engine**) add spoiler "redacted" style + rename "black" to "block" - (8f7ea67) - 0xdev

- - -

## 0.41.0 - 2026-03-17
### Package updates
- engine bumped to engine-0.39.0
- web bumped to web-0.38.0
### Global changes

- - -

## web-0.37.0 - 2026-03-17
#### Features
- (**web**) carousel fit selector in media picker + snippet fixes - (45208f2) - 0xdev
#### Bug Fixes
- (**engine**) compare slider uses clip-path for proper curtain reveal - (fd3e672) - 0xdev
- (**engine**) carousel infinite loop + str(bool) fix + fit parameter - (a5f6800) - 0xdev
- (**web**) floating sidebar uses position:fixed, no longer eats the toolbar - (e604cd6) - 0xdev

- - -

## engine-0.38.0 - 2026-03-17
#### Features
- (**engine**) carousel fit mode CSS classes - (4a0dc8e) - 0xdev
#### Bug Fixes
- (**engine**) compare slider uses clip-path for proper curtain reveal - (fd3e672) - 0xdev
- (**engine**) carousel infinite loop + str(bool) fix + fit parameter - (a5f6800) - 0xdev

- - -

## 0.40.0 - 2026-03-17
### Package updates
- engine bumped to engine-0.38.0
- web bumped to web-0.37.0
### Global changes

- - -

## engine-0.37.0 - 2026-03-16
#### Features
- (**web**) snippet fixes, new snippets, themed preview with component JS - (e8a22d9) - 0xdev
#### Bug Fixes
- (**engine**) image alignment works inside spoilers and all containers - (b746d7f) - 0xdev

- - -

## web-0.36.0 - 2026-03-16
#### Features
- (**web**) unified MediaBrowser with space tabs + multi-select - (c7a38bb) - 0xdev
- (**web**) port carousel + compare slider JS to Shadow DOM preview - (c1f4da8) - 0xdev
- (**web**) snippet fixes, new snippets, themed preview with component JS - (e8a22d9) - 0xdev
- (**web**) persistent preview cache with IndexedDB - (e360ada) - 0xdev
#### Bug Fixes
- (**web**) block snippets insert on new line, not mid-expression - (378d8ca) - 0xdev

- - -

## 0.39.0 - 2026-03-16
### Package updates
- web bumped to web-0.36.0
- engine bumped to engine-0.37.0
### Global changes

- - -

## web-0.35.0 - 2026-03-16
#### Features
- (**engine,web**) preview image editor with align/fit/width/height/scaling - (c368802) - 0xdev
- (**engine,web**) user preferences API with DB persistence - (9f39553) - 0xdev
- (**web**) replace preview iframe with Shadow DOM - (78704cf) - 0xdev
- (**web**) creation date in breadcrumb + relative save time in status bar - (48a4fbe) - 0xdev

- - -

## engine-0.36.0 - 2026-03-16
#### Features
- (**engine,web**) preview image editor with align/fit/width/height/scaling - (c368802) - 0xdev
- (**engine,web**) user preferences API with DB persistence - (9f39553) - 0xdev

- - -

## 0.38.0 - 2026-03-16
### Package updates
- engine bumped to engine-0.36.0
- web bumped to web-0.35.0
### Global changes

- - -

## web-0.34.0 - 2026-03-16
#### Features
- (**web**) editor settings — tabbed dialog, word wrap, font size - (4773048) - 0xdev
- (**web**) editor settings dialog + preview tab mode - (c908609) - 0xdev

- - -

## 0.37.0 - 2026-03-16
### Package updates
- web bumped to web-0.34.0
### Global changes

- - -

## web-0.33.0 - 2026-03-16
#### Features
- (**web**) sidebar inline/floating mode with position toggle - (4a6d9b9) - 0xdev
- (**web**) focus mode — full-pane editor or preview with tab switching - (7d189f5) - 0xdev

- - -

## 0.36.0 - 2026-03-16
### Package updates
- web bumped to web-0.33.0
### Global changes

- - -

## web-0.32.0 - 2026-03-16
#### Features
- (**web**) resizable editor/preview split + fullscreen preview - (af918ce) - 0xdev
#### Bug Fixes
- (**web**) toolbar isDirty, preview on mount, media proxy, sidebar in diff - (09bb81b) - 0xdev
- (**web**) split resize — flex overflow, iframe drag, lockable ratio - (6cb02b9) - 0xdev
- (**web**) split resize bugs — wrong container, no CM6 reflow, tiny handle - (d64863c) - 0xdev
#### Tests
- (**web**) isolate E2E tests with unique posts + parallel execution - (15f0a4b) - 0xdev
- (**web**) fix E2E tests for editor toolbar redesign - (c94a2d4) - 0xdev
- (**web**) update E2E tests for toolbar redesign (partial) - (7f544e9) - 0xdev
- (**web**) add E2E test for split lock toggle - (2e96aaa) - 0xdev
- (**web**) update E2E tests for editor toolbar redesign - (f943edb) - 0xdev
#### Refactoring
- (**web**) remove Layout panel from editor - (29c168e) - 0xdev

- - -

## 0.35.0 - 2026-03-16
### Package updates
- web bumped to web-0.32.0
### Global changes
#### Refactoring
- rename reload.py to devrun.py with Vite HMR workflow - (3f68245) - 0xdev

- - -

## web-0.31.0 - 2026-03-15
#### Features
- (**web**) floating format bar on text selection - (160a4df) - 0xdev
- (**web**) convert Publishing/License/Cover to dialog modals - (c1df5b9) - 0xdev
- (**web**) tabbed editor sidebar (Media / History / Library) - (b91a625) - 0xdev
- (**web**) add editor status bar with save state and cursor position - (cb8ca7d) - 0xdev
- (**web**) import .typ files into editor - (3724f8d) - 0xdev
- (**web**) remember last open side panel via localStorage - (d5d1fe1) - 0xdev
#### Tests
- (**web**) add fast-check property tests for ensureImport + licenseName - (f13c5f6) - 0xdev
#### Refactoring
- (**web**) redesign editor top bar — 14 items down to 7 - (e1d6c1d) - 0xdev
- (**web**) extract editor composables from EditorPage - (07dc2c5) - 0xdev

- - -

## engine-0.35.1 - 2026-03-15
#### Bug Fixes
- (**engine**) write sakka.typ stub for tinymist LSP import resolution - (f5ae850) - 0xdev
#### Tests
- (**engine**) complete proptest coverage — 50 property tests total - (196a011) - 0xdev

- - -

## 0.34.0 - 2026-03-15
### Package updates
- engine bumped to engine-0.35.1
- web bumped to web-0.31.0
### Global changes
#### Miscellaneous Chores
- gitignore sakka.typ LSP stub - (06e427a) - 0xdev

- - -

## engine-0.35.0 - 2026-03-15
#### Features
- (**engine**) add proptest property-based testing across 3 crates - (7a4217a) - 0xdev
- (**engine**) #media() accepts native Typst values for width/height - (6ce7c6a) - 0xdev
#### Miscellaneous Chores
- (**engine**) check in proptest regression seeds - (9857381) - 0xdev

- - -

## web-0.30.0 - 2026-03-15
#### Features
- (**web**) syntax-highlighted Typst code blocks in LSP hover tooltips - (c32537a) - 0xdev
#### Tests
- (**web**) add fast-check property tests + mediaPath regression test - (35ca697) - 0xdev
- (**web**) add 14 tests for hover tooltip Typst syntax tokenizer - (10a79aa) - 0xdev

- - -

## 0.33.0 - 2026-03-15
### Package updates
- web bumped to web-0.30.0
- engine bumped to engine-0.35.0
### Global changes
#### Features
- (**engine**) add proptest property-based testing across 3 crates - (7a4217a) - 0xdev

- - -

## web-0.29.1 - 2026-03-15
#### Bug Fixes
- (**web**) render markdown in LSP hover tooltips - (c455389) - 0xdev
- (**web**) strip /media/ prefix when inserting #media() from panel - (b328f41) - 0xdev
- (**web**) auto-import sakka.typ helpers when inserting via toolbar - (f9a81ab) - 0xdev

- - -

## engine-0.34.0 - 2026-03-15
#### Features
- (**engine**) add fit, height, scaling params to #media() helper - (c3d6300) - 0xdev
#### Bug Fixes
- (**engine**) fetchpriority=high on first cover image, not first card - (44ba35b) - 0xdev
#### Tests
- (**engine**) verify Typst #figure() works with #media() - (5491be3) - 0xdev
#### Miscellaneous Chores
- (**engine**) remove dead code — unused content_hash and stale import - (94ceac5) - 0xdev

- - -

## 0.32.0 - 2026-03-15
### Package updates
- engine bumped to engine-0.34.0
- web bumped to web-0.29.1
### Global changes

- - -

## engine-0.33.0 - 2026-03-15
#### Features
- (**engine**) automatic WebP/JXL image conversion with content negotiation - (f5a8ff7) - 0xdev
- (**engine**) replace background-image with <img> for LCP discovery - (c71ba95) - 0xdev
- (**engine**) Lighthouse performance optimizations (87 → 92+) - (9b64707) - 0xdev
- (**engine,web**) per-space default license with cascade - (f7deae6) - 0xdev

- - -

## web-0.29.0 - 2026-03-15
#### Features
- (**engine,web**) per-space default license with cascade - (f7deae6) - 0xdev
#### Refactoring
- (**web**) extract LicensePicker component from 4 duplicate implementations - (b389d28) - 0xdev

- - -

## 0.31.0 - 2026-03-15
### Package updates
- web bumped to web-0.29.0
- engine bumped to engine-0.33.0
### Global changes

- - -

## engine-0.32.0 - 2026-03-15
#### Features
- (**engine**) custom crawler policy with individual flag control - (988a8f7) - 0xdev

- - -

## web-0.28.0 - 2026-03-15
#### Features
- (**web**) custom tier UI for bot protection settings - (c3ecb99) - 0xdev
- (**web**) DisclosureSection, reactive discard, themes page improvements - (ad5e572) - 0xdev
#### Refactoring
- (**web**) eliminate code smells — type safety, named constants, DRY patterns - (df97977) - 0xdev
- (**web**) extract EditorPage into focused composables - (0a16f19) - 0xdev
- (**web**) centralize auth token and error message handling - (77e0027) - 0xdev
- (**web**) replace relative imports with @/ path alias - (4fd42bf) - 0xdev
- (**web**) standardize loading and save patterns across pages - (6782676) - 0xdev

- - -

## 0.30.0 - 2026-03-15
### Package updates
- web bumped to web-0.28.0
- engine bumped to engine-0.32.0
### Global changes

- - -

## engine-0.31.0 - 2026-03-14
#### Features
- robots.txt preview, canary verification API + UI - (6564ac5) - 0xdev
#### Refactoring
- (**engine**) extract watcher and security_headers from serve.rs - (18968bc) - 0xdev
- (**engine**) extract admin_bar module from builder.rs - (8d193e1) - 0xdev
- (**engine**) split api/media.rs into directory module - (8a99144) - 0xdev
- (**engine**) split api/themes.rs into directory module - (73d33c6) - 0xdev

- - -

## web-0.27.0 - 2026-03-14
#### Features
- (**web**) shared sticky save footer for settings tabs - (3ec0ba7) - 0xdev
- robots.txt preview, canary verification API + UI - (6564ac5) - 0xdev
#### Bug Fixes
- (**web**) repair 8 broken E2E tests from stale selectors - (7db653d) - 0xdev
#### Tests
- (**web**) update E2E tests for settings redesign - (e6079b5) - 0xdev
#### Refactoring
- (**web**) rename Crawler Defense to Bot Protection - (6866fc2) - 0xdev
- (**web**) split General settings into Site + Preferences tabs - (ed74ac2) - 0xdev

- - -

## 0.29.0 - 2026-03-14
### Package updates
- web bumped to web-0.27.0
- engine bumped to engine-0.31.0
### Global changes

- - -

## web-0.26.0 - 2026-03-14
#### Features
- (**web**) crawler defense settings page + E2E tests - (4d1e65b) - 0xdev

- - -

## engine-0.30.0 - 2026-03-14
#### Features
- (**engine**) tiered crawler defense system - (d7d89cf) - 0xdev

- - -

## 0.28.0 - 2026-03-14
### Package updates
- engine bumped to engine-0.30.0
- web bumped to web-0.26.0
### Global changes

- - -

## web-0.25.0 - 2026-03-14
#### Features
- (**web**) drag-and-drop media upload in editor - (5644c29) - 0xdev
- data-driven snippet toolbar with API endpoint - (0455687) - 0xdev
- spoiler label i18n — presets, icons, and locale-aware reveal text - (ebe6261) - 0xdev
#### Refactoring
- (**web**) deduplicate image regex + fix type safety - (48dd6ab) - 0xdev

- - -

## engine-0.29.0 - 2026-03-14
#### Features
- data-driven snippet toolbar with API endpoint - (0455687) - 0xdev
- spoiler label i18n — presets, icons, and locale-aware reveal text - (ebe6261) - 0xdev

- - -

## 0.27.0 - 2026-03-14
### Package updates
- engine bumped to engine-0.29.0
- web bumped to web-0.25.0
### Global changes

- - -

## engine-0.28.0 - 2026-03-14
#### Features
- (**engine**) security hardening — timeouts, validation, sanitization, audit - (ec1b112) - 0xdev

- - -

## 0.26.0 - 2026-03-14
### Package updates
- engine bumped to engine-0.28.0
### Global changes
#### Miscellaneous Chores
- gitignore security architecture doc - (9488476) - 0xdev

- - -

## web-0.24.2 - 2026-03-14
#### Bug Fixes
- (**web**) use forward slashes in E2E global setup paths - (6a47d07) - 0xdev
- (**web**) handle 204 No Content responses in API client - (f88609e) - 0xdev
#### Tests
- (**web**) E2E tests for layout, home sections, invitations, fonts, theme save, editor settings, and settings export - (bc34362) - 0xdev
- (**web**) set up vitest with unit tests for utility modules - (39c0e9b) - 0xdev

- - -

## 0.25.2 - 2026-03-14
### Package updates
- web bumped to web-0.24.2
### Global changes

- - -

## web-0.24.1 - 2026-03-14
#### Bug Fixes
- (**web**) prevent memory leaks from uncleared timers and RAF callbacks - (b69bd17) - 0xdev
- (**web**) use LSP tickets instead of raw session tokens in WebSocket URLs - (a430f79) - 0xdev

- - -

## 0.25.1 - 2026-03-14
### Package updates
- web bumped to web-0.24.1
### Global changes

- - -

## engine-0.27.0 - 2026-03-14
#### Features
- (**engine**) auto-add HSTS header when base_url uses HTTPS - (6628d1b) - 0xdev
#### Bug Fixes
- (**engine**) recover from poisoned Mutex in all handlers - (490dc29) - 0xdev
- (**engine**) update space column in cross-space category move - (365cbb0) - 0xdev
- (**engine**) sync DB index after git restore - (8c11596) - 0xdev
- (**engine**) recover from poisoned Mutex in rate limiter - (98b4de6) - 0xdev
- (**engine**) security hardening — symlinks, path canonicalization, HTTPS - (f0655bf) - 0xdev
#### Performance Improvements
- (**engine**) eliminate doubled backlinks query in notes index - (498d64f) - 0xdev
- (**engine**) zero-allocation multi_hash for build cache keys - (145ae63) - 0xdev
- (**engine**) cover dedup, find_post_by_path O(1), max_by for latest - (f8bcc6e) - 0xdev
- (**engine**) O(1) lookups, OG caching, spawn_blocking, batch writes - (b8651be) - 0xdev
#### Tests
- (**engine**) regression tests for sitemap percent encoding - (afd6efc) - 0xdev
- (**engine**) regression tests for symlink skip and admin bar injection - (3aa63dd) - 0xdev
- (**engine**) regression tests for theme file path traversal - (f838f3d) - 0xdev
- (**engine**) regression tests for RBAC and slug validation - (c71e31c) - 0xdev

- - -

## 0.25.0 - 2026-03-14
### Package updates
- engine bumped to engine-0.27.0
### Global changes

- - -

## engine-0.26.1 - 2026-03-13
#### Bug Fixes
- (**engine**) code quality — wikilink escaping, lazy regex, sitemap encoding - (ce6077e) - 0xdev
- (**engine**) runtime — spawn_blocking for bcrypt/publish_at, CORS origin, mutex - (cc7a44d) - 0xdev
- (**engine**) data consistency — author_id, category DB sync, settings errors - (016e48a) - 0xdev
- (**engine**) security hardening — auth guards, path traversal, error propagation - (d6778a0) - 0xdev

- - -

## 0.24.1 - 2026-03-13
### Package updates
- engine bumped to engine-0.26.1
### Global changes

- - -

## engine-0.26.0 - 2026-03-13
#### Features
- (**engine,web**) settings export and import - (9916729) - 0xdev

- - -

## web-0.24.0 - 2026-03-13
#### Features
- (**engine,web**) settings export and import - (9916729) - 0xdev

- - -

## 0.24.0 - 2026-03-13
### Package updates
- web bumped to web-0.24.0
- engine bumped to engine-0.26.0
### Global changes

- - -

## engine-0.25.0 - 2026-03-13
#### Features
- (**engine**) WOFF2-only font uploads with header validation - (7b87699) - 0xdev
- (**engine,web**) per-theme font management with auto @font-face - (1abef4c) - 0xdev
- per-theme font management with WOFF2 upload + auto @font-face - (4ff57b7) - 0xdev

- - -

## web-0.23.0 - 2026-03-13
#### Features
- (**engine,web**) per-theme font management with auto @font-face - (1abef4c) - 0xdev
- per-theme font management with WOFF2 upload + auto @font-face - (4ff57b7) - 0xdev
#### Refactoring
- (**web**) font picker UX — side panel + SearchSelect - (aed6b68) - 0xdev

- - -

## 0.23.0 - 2026-03-13
### Package updates
- web bumped to web-0.23.0
- engine bumped to engine-0.25.0
### Global changes

- - -

## web-0.22.0 - 2026-03-13
#### Features
- (**web**) media page select mode + preview zoom/pan - (989a275) - 0xdev
- admin bar for logged-in readers — floating + strip variants - (72189dc) - 0xdev
#### Bug Fixes
- (**engine**) admin bar — engine-level injection + strip fixes - (b5d04de) - 0xdev

- - -

## engine-0.24.0 - 2026-03-13
#### Features
- (**engine**) auto-update content references on media move/rename - (6b23343) - 0xdev
- (**engine**) admin bar — style toggle + dashboard link dedup - (e9eee61) - 0xdev
- admin bar for logged-in readers — floating + strip variants - (72189dc) - 0xdev
#### Bug Fixes
- (**engine**) admin bar — engine-level injection + strip fixes - (b5d04de) - 0xdev

- - -

## 0.22.0 - 2026-03-13
### Package updates
- engine bumped to engine-0.24.0
- web bumped to web-0.22.0
### Global changes

- - -

## web-0.21.0 - 2026-03-12
#### Features
- (**engine**) space visibility — public, unlisted, private - (291e731) - 0xdev
#### Miscellaneous Chores
- merge feat/space-visibility - (e4c97a4) - 0xdev

- - -

## engine-0.23.0 - 2026-03-12
#### Features
- (**engine**) space visibility — public, unlisted, private - (291e731) - 0xdev
#### Miscellaneous Chores
- merge feat/space-visibility - (e4c97a4) - 0xdev

- - -

## 0.21.0 - 2026-03-12
### Package updates
- engine bumped to engine-0.23.0
- web bumped to web-0.21.0
### Global changes

- - -

## web-0.20.0 - 2026-03-12
#### Features
- (**engine**) home page sections system + space-level post nav - (bd0fe94) - 0xdev
- (**engine**) category icons in wiki lanes - (c2b24aa) - 0xdev
- (**engine**) cover art display modes — banner, dominant, glass - (42ed5d2) - 0xdev
- (**engine**) category accent colors with auto-palette fallback - (531ff76) - 0xdev
- (**web**) visual layout preset picker for blog spaces - (b42b5af) - 0xdev
- (**web**) theme editor CSS variables + space layout selector - (30e8986) - 0xdev
- space-scoped media organization + scalable space filter - (ba08328) - 0xdev
- media page redesign — rich metadata, usage tracking, multi-type preview - (00c9091) - 0xdev
#### Bug Fixes
- (**engine**) dev-mode fixes + server logging - (218de20) - 0xdev
#### Refactoring
- (**web**) hide system files by default, remove backend badge - (d4906fc) - 0xdev
- (**web**) migrate #web-img references to #media - (451aaf8) - 0xdev
#### Miscellaneous Chores
- merge feat/reader-redesign — layouts, media, sections - (1937a45) - 0xdev

- - -

## engine-0.22.0 - 2026-03-12
#### Features
- (**engine**) home page sections system + space-level post nav - (bd0fe94) - 0xdev
- (**engine**) category icons in wiki lanes - (c2b24aa) - 0xdev
- (**engine**) _meta/ media prefix convention for system files - (abe24df) - 0xdev
- (**engine**) content lanes layout for wiki index - (b1c2a2d) - 0xdev
- (**engine**) cover art display modes — banner, dominant, glass - (42ed5d2) - 0xdev
- (**engine**) category accent colors with auto-palette fallback - (531ff76) - 0xdev
- (**engine**) per-space theme CSS isolation + cover art fixes - (8d4011f) - 0xdev
- (**engine**) notes date grouping by month - (4c4a8eb) - 0xdev
- (**engine**) floating TOC + reader settings popover - (d9882d9) - 0xdev
- (**engine**) notes backlinks + connections sidebar - (eb33849) - 0xdev
- (**engine**) sections-based composable layout system - (d5a7d40) - 0xdev
- (**engine**) type-prefixed URLs + symmetric nav + blog directory - (7fab01f) - 0xdev
- (**engine**) reader redesign — layouts, directories, nav, filtering - (aae4496) - 0xdev
- (**engine**) template modernization — card layouts, 404 redesign, footer - (f1a2fb4) - 0xdev
- (**engine**) post enhancements — read time, TOC, prev/next, cover, code copy - (2c93f22) - 0xdev
- (**engine**) bundle Inter font in default theme - (064786e) - 0xdev
- (**engine**) CSS refresh + CSP-compliant theme scaffold - (5144b44) - 0xdev
- space-scoped media organization + scalable space filter - (ba08328) - 0xdev
- media page redesign — rich metadata, usage tracking, multi-type preview - (00c9091) - 0xdev
#### Bug Fixes
- (**engine**) reader width settings overridden by builder CSS injection - (f0dcbe7) - 0xdev
- (**engine**) restore migration 0026 + add log timestamp - (c839932) - 0xdev
- (**engine**) dev-mode fixes + server logging - (218de20) - 0xdev
#### Miscellaneous Chores
- merge feat/reader-redesign — layouts, media, sections - (1937a45) - 0xdev

- - -

## 0.20.0 - 2026-03-12
### Package updates
- engine bumped to engine-0.22.0
- web bumped to web-0.20.0
### Global changes
#### Features
- (**engine**) reader redesign — layouts, directories, nav, filtering - (aae4496) - 0xdev
#### Bug Fixes
- (**engine**) restore migration 0026 + add log timestamp - (c839932) - 0xdev
- (**engine**) dev-mode fixes + server logging - (218de20) - 0xdev
#### Miscellaneous Chores
- merge feat/reader-redesign — layouts, media, sections - (1937a45) - 0xdev
- add engine/.trash/ to gitignore - (42e1460) - 0xdev

- - -

## web-0.19.0 - 2026-03-08
#### Features
- (**engine**) #compare() image comparison slider - (271ff66) - 0xdev
- global layout settings page - (e3f4d76) - 0xdev
- og:image social card generation - (d9fe528) - 0xdev
#### Miscellaneous Chores
- gitignore Playwright auth state - (dab16b3) - 0xdev

- - -

## engine-0.21.0 - 2026-03-08
#### Features
- (**engine**) #compare() image comparison slider - (271ff66) - 0xdev
- global layout settings page - (e3f4d76) - 0xdev
- og:image social card generation - (d9fe528) - 0xdev

- - -

## 0.19.0 - 2026-03-08
### Package updates
- engine bumped to engine-0.21.0
- web bumped to web-0.19.0
### Global changes
#### Features
- add Containerfile for Podman/Docker builds - (18b081d) - 0xdev
#### Miscellaneous Chores
- gitignore Playwright auth state - (dab16b3) - 0xdev

- - -

## engine-0.20.0 - 2026-03-07
#### Features
- (**engine**) parallel compilation with rayon - (352b9ac) - 0xdev
- (**engine**) write rate limiter for mutation endpoints - (6d54a5d) - 0xdev
- (**engine**) JSON-LD structured data + license badges in post footer - (774124e) - 0xdev
- (**engine**) component CSS for carousel + spoiler in default theme - (0ae21fb) - 0xdev

- - -

## 0.18.0 - 2026-03-07
### Package updates
- engine bumped to engine-0.20.0
### Global changes

- - -

## engine-0.19.1 - 2026-03-07
#### Bug Fixes
- (**engine**) DB hardening — 8 audit findings - (386e822) - 0xdev
#### Refactoring
- (**engine**) replace include_str! scaffold with include_dir! - (977dfbf) - 0xdev

- - -

## 0.17.1 - 2026-03-07
### Package updates
- engine bumped to engine-0.19.1
### Global changes

- - -

## engine-0.19.0 - 2026-03-07
#### Features
- (**engine**) #media() Typst helper for images and video - (5ee4e84) - 0xdev
- (**engine**) carousel Typst component, DB migration, and config registry - (4a6e03c) - 0xdev
- carousel image fit setting (Fill / Fit / Cover) - (13c1ceb) - 0xdev
#### Bug Fixes
- (**engine**) graceful fallback for missing preview assets in fixtures - (28705fe) - 0xdev
- (**web**) carousel JS, UnoCSS safelist, and gallery cleanup - (84fd90b) - 0xdev

- - -

## web-0.18.0 - 2026-03-07
#### Features
- carousel image fit setting (Fill / Fit / Cover) - (13c1ceb) - 0xdev
#### Bug Fixes
- (**web**) carousel JS, UnoCSS safelist, and gallery cleanup - (84fd90b) - 0xdev
#### Refactoring
- (**web**) modularize component editor into per-component modules - (67287a3) - 0xdev

- - -

## 0.17.0 - 2026-03-07
### Package updates
- web bumped to web-0.18.0
- engine bumped to engine-0.19.0
### Global changes

- - -

## web-0.17.0 - 2026-03-06
#### Features
- (**engine**) content license system with site default and per-post override - (93e5f97) - 0xdev
- (**web**) move spoiler reveal label into dedicated Text tab - (697bf4c) - 0xdev
- (**web**) license badge and quick-edit dropdown in posts table - (7f6022f) - 0xdev
- (**web**) license picker in post editor - (7aa9dc7) - 0xdev
#### Bug Fixes
- (**web**) widen SearchSelect dropdown for secondary descriptions - (e0d05f6) - 0xdev
#### Refactoring
- (**web**) extract shared license options into data module - (86eddd8) - 0xdev

- - -

## engine-0.18.0 - 2026-03-06
#### Features
- (**engine**) content license system with site default and per-post override - (93e5f97) - 0xdev

- - -

## 0.16.0 - 2026-03-06
### Package updates
- engine bumped to engine-0.18.0
- web bumped to web-0.17.0
### Global changes

- - -

## engine-0.17.0 - 2026-03-06
#### Features
- (**engine**) site settings DB migration + typed component registry - (40a9404) - 0xdev
- UiEditor + Components gallery + Spoiler editor (Phase 7 C2) - (88572b1) - 0xdev
- OIDC login, invitation UI, CLI auth, TOTP 2FA - (ebbe67c) - 0xdev

- - -

## web-0.16.0 - 2026-03-06
#### Features
- UiEditor + Components gallery + Spoiler editor (Phase 7 C2) - (88572b1) - 0xdev
- OIDC login, invitation UI, CLI auth, TOTP 2FA - (ebbe67c) - 0xdev
#### Refactoring
- (**web**) standardize list UI with ItemRow + SectionCard divided prop - (25dcae3) - 0xdev

- - -

## 0.15.0 - 2026-03-06
### Package updates
- web bumped to web-0.16.0
- engine bumped to engine-0.17.0
### Global changes

- - -

## engine-0.16.0 - 2026-03-04
#### Features
- (**engine**) extract Cargo workspace crates - (31af8e8) - 0xdev

- - -

## 0.14.0 - 2026-03-04
### Package updates
- engine bumped to engine-0.16.0
### Global changes
#### Features
- (**engine**) extract Cargo workspace crates - (31af8e8) - 0xdev
#### Miscellaneous Chores
- correct cog bump guidance: use --auto, global tag is harmless - (d24aac3) - 0xdev

- - -

## engine-0.15.0 - 2026-03-04
#### Features
- (**engine**) wire all dead-code items, add admin API endpoints - (e0faf28) - 0xdev

- - -

## 0.13.0 - 2026-03-04
### Package updates
- engine bumped to engine-0.15.0
### Global changes
#### Features
- (**engine**) critical security hardening — RBAC, sandboxing, author tracking - (a4d091b) - 0xdev
#### Miscellaneous Chores
- (**version**) web-0.15.0 - (6784ac6) - 0xdev
- (**version**) engine-0.14.0 - (231534b) - 0xdev
- gitignore runtime sakka.sqlite at project root - (16b44b1) - 0xdev
- rename sakka.db → sakka.sqlite; gitignore engine/ DB artifacts - (901c34b) - 0xdev

- - -

## web-0.15.0 - 2026-03-04
#### Features
- (**web**) passkey login, profile page, and E2E auth coverage - (29a2279) - 0xdev
- (**web**) command palette (Ctrl+K) - (75ff67e) - 0xdev
#### Bug Fixes
- LSP hover flicker and sakka.typ import error - (6b0a361) - 0xdev
#### Refactoring
- (**web**) extract shared UI components and composables - (361eb7b) - 0xdev

- - -

## engine-0.14.0 - 2026-03-04
#### Features
- (**engine**) WebAuthn passkey authentication - (7c32550) - 0xdev
- (**engine**) audit logging + tracing infrastructure - (a372cfe) - 0xdev
- (**engine**) critical security hardening — RBAC, sandboxing, author tracking - (a4d091b) - 0xdev
- (**engine**) session-based auth middleware (Phase 8 Step 3) - (4aa8b51) - 0xdev
- (**engine**) feature-complete DB schema (Phase 8 Step 2) - (602bd00) - 0xdev
- (**engine**) users table + multi-user schema foundation - (f42af4b) - 0xdev
- (**engine**) Phase 8 — SQLite post index - (06d129d) - 0xdev
#### Bug Fixes
- (**engine**) architectural security fixes — bcrypt, RBAC, AuthUser consistency - (56d695d) - 0xdev
- (**engine**) security hardening — auth, rate limiting, LSP tickets - (1bbd090) - 0xdev
- (**engine**) harden LSP WebSocket endpoint - (c700712) - 0xdev
- LSP hover flicker and sakka.typ import error - (6b0a361) - 0xdev
#### Miscellaneous Chores
- rename sakka.db → sakka.sqlite; gitignore engine/ DB artifacts - (901c34b) - 0xdev

- - -

## engine-0.13.0 - 2026-03-03
#### Features
- Tinymist LSP + wasm_preview cleanup (Phase 7 B) - (1e90ff3) - 0xdev

- - -

## web-0.14.0 - 2026-03-03
#### Features
- Tinymist LSP + wasm_preview cleanup (Phase 7 B) - (1e90ff3) - 0xdev

- - -

## 0.12.0 - 2026-03-03
### Package updates
- web bumped to web-0.14.0
- engine bumped to engine-0.13.0
### Global changes
#### Features
- Tinymist LSP + wasm_preview cleanup (Phase 7 B) - (1e90ff3) - 0xdev

- - -

## engine-0.12.0 - 2026-03-02
#### Features
- Lezer grammar + editor settings tab (Phase 7 C1) - (2106efd) - 0xdev

- - -

## web-0.13.0 - 2026-03-02
#### Features
- Lezer grammar + editor settings tab (Phase 7 C1) - (2106efd) - 0xdev

- - -

## 0.11.0 - 2026-03-02
### Package updates
- web bumped to web-0.13.0
- engine bumped to engine-0.12.0
### Global changes

- - -

## web-0.12.0 - 2026-03-02
#### Features
- (**web**) type filter and badges in content list - (3d18605) - 0xdev
- per-type templates and admin UI for wiki and notes - (2601554) - 0xdev
- per-type content model: parent field and children_of() - (57420f5) - 0xdev
- add space type field (blog, wiki, notes) - (43a8ef8) - 0xdev
#### Performance Improvements
- optimize CMS loading with cache headers and fewer chunks - (743a0ad) - 0xdev
#### Refactoring
- (**engine**) vendor highlight.js, drop CDN dependency - (4668633) - 0xdev
- rename CMS route from /_admin to /_kanri - (c71734e) - 0xdev

- - -

## engine-0.11.0 - 2026-03-02
#### Features
- (**engine**) dark/light mode theme switcher (A3) - (715c0bc) - 0xdev
- (**engine**) reader-facing search (A2) - (c1ed8cf) - 0xdev
- (**engine**) wikilinks [[slug]] and [[slug|Text]] syntax - (ac485f1) - 0xdev
- (**engine**) Lighthouse performance and SEO optimizations - (b7e9b6d) - 0xdev
- per-type templates and admin UI for wiki and notes - (2601554) - 0xdev
- per-type content model: parent field and children_of() - (57420f5) - 0xdev
- add space type field (blog, wiki, notes) - (43a8ef8) - 0xdev
#### Performance Improvements
- optimize CMS loading with cache headers and fewer chunks - (743a0ad) - 0xdev
#### Refactoring
- (**engine**) vendor highlight.js, drop CDN dependency - (4668633) - 0xdev
- rename CMS route from /_admin to /_kanri - (c71734e) - 0xdev

- - -

## 0.10.0 - 2026-03-02
### Package updates
- engine bumped to engine-0.11.0
- web bumped to web-0.12.0
### Global changes
#### Refactoring
- rename CMS route from /_admin to /_kanri - (c71734e) - 0xdev

- - -

## web-0.11.1 - 2026-03-02
#### Bug Fixes
- (**web**) preview pane iframe fills available space - (6e21d8b) - 0xdev
#### Refactoring
- (**web**) merge DateTimeInput into DateInput with time prop - (8855cf0) - 0xdev
- (**web**) standardize publishing sidebar inputs - (d604f77) - 0xdev

- - -

## engine-0.10.0 - 2026-03-02
#### Features
- (**engine**) sitemap, Open Graph meta tags, and build hooks - (aeaa700) - 0xdev
#### Bug Fixes
- (**engine**) return Typst errors as 400 in preview endpoint - (5d3754a) - 0xdev

- - -

## 0.9.0 - 2026-03-02
### Package updates
- engine bumped to engine-0.10.0
- web bumped to web-0.11.1
### Global changes
#### Miscellaneous Chores
- (**version**) web-0.11.0 - (3f6c4f5) - 0xdev
- (**version**) engine-0.9.0 - (0240cba) - 0xdev
- (**version**) web-0.10.0 - (269deaf) - 0xdev
- (**version**) engine-0.8.1 - (709342e) - 0xdev

- - -

## web-0.11.0 - 2026-03-02
#### Features
- library visual upgrade, live bundle versions, and freeze support - (48cd473) - 0xdev
- library system with @preview packages, bundles, and universe browser - (82937bb) - 0xdev

- - -

## engine-0.9.0 - 2026-03-02
#### Features
- library visual upgrade, live bundle versions, and freeze support - (48cd473) - 0xdev
- library system with @preview packages, bundles, and universe browser - (82937bb) - 0xdev

- - -

## web-0.10.0 - 2026-03-01
#### Features
- (**web**) inline quick edit for content list - (62cde3c) - 0xdev
- (**web**) visual post creation flow with location picker modal - (9947e60) - 0xdev
#### Refactoring
- (**web**) extract BaseModal, add test data attributes - (e776809) - 0xdev
- (**web**) extract ToggleSwitch and DateInput shared components - (cdc29e8) - 0xdev

- - -

## engine-0.8.1 - 2026-03-01
#### Bug Fixes
- (**engine**) move blocking ops to spawn_blocking, exempt loopback from rate limit - (74535b5) - 0xdev

- - -

## web-0.9.0 - 2026-03-01
#### Features
- (**web**) snapshot-based dirty tracking with useFormSnapshot - (f6d7998) - 0xdev
- (**web**) add layout edit mode with drag-and-drop block reordering - (e590e5d) - 0xdev
- add publishing settings and expand date format options - (cf80cfb) - 0xdev
- add date format setting (text vs numeric) - (99ddf4c) - 0xdev
- locale-aware date formatting with i18n labels - (f16816c) - 0xdev
#### Bug Fixes
- schedule publish_at cleared on draft→scheduled transition - (08e1c0a) - 0xdev
#### Tests
- (**web**) add E2E tests for SearchSelect multi mode - (6c4537d) - 0xdev
- (**web**) add E2E tests for locale settings - (d73eaed) - 0xdev
#### Refactoring
- (**web**) standardize buttons with UnoCSS shortcuts - (d80d720) - 0xdev
- (**web**) decompose large pages into focused child components - (d6f53bf) - 0xdev
- (**web**) decompose editor into micro editor block system - (7676346) - 0xdev
- (**web**) merge TagInput into SearchSelect - (5e2ad92) - 0xdev

- - -

## engine-0.8.0 - 2026-03-01
#### Features
- add publishing settings and expand date format options - (cf80cfb) - 0xdev
- add date format setting (text vs numeric) - (99ddf4c) - 0xdev
- locale-aware date formatting with i18n labels - (f16816c) - 0xdev
#### Bug Fixes
- schedule publish_at cleared on draft→scheduled transition - (08e1c0a) - 0xdev
#### Tests
- add robustness tests and serialize git commits - (6c13a84) - 0xdev

- - -

## 0.8.0 - 2026-03-01
### Package updates
- engine bumped to engine-0.8.0
- web bumped to web-0.9.0
### Global changes

- - -

## web-0.8.0 - 2026-02-28
#### Features
- (**web**) add SearchSelect component, replace native selects - (4bfe12b) - 0xdev
- slug editor with inline rename support - (380ce6a) - 0xdev
#### Bug Fixes
- (**web**) use home page for theme editor preview - (a162f7a) - 0xdev
- validate slugs on space/category creation, update E2E for SearchSelect - (841563b) - 0xdev
#### Refactoring
- (**web**) replace all native selects with SearchSelect - (1673062) - 0xdev
- (**web**) extract PostMetaEditor component with Design H layout - (8ff24b8) - 0xdev

- - -

## engine-0.7.0 - 2026-02-28
#### Features
- slug editor with inline rename support - (380ce6a) - 0xdev
#### Bug Fixes
- validate slugs on space/category creation, update E2E for SearchSelect - (841563b) - 0xdev

- - -

## 0.7.0 - 2026-02-28
### Package updates
- engine bumped to engine-0.7.0
- web bumped to web-0.8.0
### Global changes
#### Refactoring
- (**web**) replace all native selects with SearchSelect - (1673062) - 0xdev

- - -

## engine-0.6.0 - 2026-02-27
#### Features
- add soft delete with .trash/ directory and trash API - (6c168e0) - 0xdev
- add version notes to editor save - (8eec681) - 0xdev
#### Bug Fixes
- add rate limiting, body size limits, and magic byte validation - (5d0ef4d) - 0xdev
- security hardening — secrets isolation, input validation, XSS prevention - (3b742ce) - 0xdev
#### Miscellaneous Chores
- add supply chain security tooling - (4472167) - 0xdev

- - -

## web-0.7.0 - 2026-02-27
#### Features
- (**web**) add move posts UI, trash page, and E2E tests - (ea97d59) - 0xdev
- (**web**) add localStorage autosave and version note UI - (ef65c95) - 0xdev
- add version notes to editor save - (8eec681) - 0xdev
#### Bug Fixes
- add rate limiting, body size limits, and magic byte validation - (5d0ef4d) - 0xdev
- security hardening — secrets isolation, input validation, XSS prevention - (3b742ce) - 0xdev

- - -

## 0.6.0 - 2026-02-27
### Package updates
- web bumped to web-0.7.0
- engine bumped to engine-0.6.0
### Global changes
#### Bug Fixes
- security hardening — secrets isolation, input validation, XSS prevention - (3b742ce) - 0xdev
#### Miscellaneous Chores
- gitignore engine/media/ runtime artifact - (52e0ae6) - 0xdev
- add supply chain security tooling - (4472167) - 0xdev

- - -

## engine-0.5.0 - 2026-02-26
#### Features
- rework category delete to always preserve posts - (63c237f) - 0xdev
- add decorative image layer to themes - (1edf790) - 0xdev
#### Refactoring
- simplify theme model with immutable default - (9577a5b) - 0xdev

- - -

## web-0.6.0 - 2026-02-26
#### Features
- (**web**) add post selection and delete to content page - (7470512) - 0xdev
- rework category delete to always preserve posts - (63c237f) - 0xdev
#### Bug Fixes
- (**web**) theme editor color picker positioning and refresh behavior - (f1dfbeb) - 0xdev
#### Refactoring
- (**web**) fix bugs and extract shared patterns - (ba35fba) - 0xdev

- - -

## 0.5.0 - 2026-02-26
### Package updates
- web bumped to web-0.6.0
- engine bumped to engine-0.5.0
### Global changes
#### Features
- (**web**) redesign theme editor with grouped sidebar layout - (482eb7d) - 0xdev
#### Bug Fixes
- correct cog web pre_bump_hook path - (28c762b) - 0xdev
#### Miscellaneous Chores
- (**version**) web-0.5.0 - (34e6d51) - 0xdev

- - -

## web-0.5.0 - 2026-02-26
#### Features
- (**web**) redesign theme editor with grouped sidebar layout - (482eb7d) - 0xdev
- (**web**) add Typst syntax highlighting and autocomplete - (ebdb3a6) - 0xdev
- (**web**) add insert toolbar and post media panel to editor - (d37cfc2) - 0xdev
- add decorative image layer to themes - (1edf790) - 0xdev
#### Refactoring
- simplify theme model with immutable default - (9577a5b) - 0xdev
#### Miscellaneous Chores
- (**web**) update web dependencies - (96d439e) - 0xdev

- - -

## engine-0.4.0 - 2026-02-25
#### Features
- add media settings UI and S3 backend tests - (bff7f75) - 0xdev
- add tag autocomplete with API endpoint - (9317a2e) - 0xdev
- refactor media to flat directory with backend abstraction - (c421ffa) - 0xdev
- unify theme editor with per-space style overrides - (cea04e2) - 0xdev
- add visual theme editor with color picker - (e4f1f98) - 0xdev
#### Bug Fixes
- prevent blank line accumulation on post save - (57495d6) - 0xdev

- - -

## web-0.4.0 - 2026-02-25
#### Features
- add media settings UI and S3 backend tests - (bff7f75) - 0xdev
- add include/exclude tag filter modal to content page - (57fdc3e) - 0xdev
- add tag autocomplete with API endpoint - (9317a2e) - 0xdev
- refactor media to flat directory with backend abstraction - (c421ffa) - 0xdev
- unify theme editor with per-space style overrides - (cea04e2) - 0xdev
- add visual theme editor with color picker - (e4f1f98) - 0xdev

- - -

## 0.4.0 - 2026-02-25
### Package updates
- web bumped to web-0.4.0
- engine bumped to engine-0.4.0
### Global changes

- - -

## web-0.3.0 - 2026-02-23
#### Features
- add editor diff view and squash-on-publish - (761e605) - 0xdev
#### Miscellaneous Chores
- update dependencies - (eea3ea8) - 0xdev

- - -

## engine-0.3.0 - 2026-02-23
#### Features
- add editor diff view and squash-on-publish - (761e605) - 0xdev
#### Miscellaneous Chores
- update dependencies - (eea3ea8) - 0xdev

- - -

## 0.3.0 - 2026-02-23
### Package updates
- engine bumped to engine-0.3.0
- web bumped to web-0.3.0
### Global changes

- - -

## web-0.2.0 - 2026-02-22
#### Features
- add git-based version history and remote sync - (0a3e98d) - 0xdev
- add settings sub-navigation with tab sections - (1129879) - 0xdev
- add theme management - (af48238) - 0xdev
#### Refactoring
- extract reusable UI components - (5fa5a8c) - 0xdev
- restructure CMS sidebar into grouped sections - (e44842e) - 0xdev

- - -

## engine-0.2.0 - 2026-02-22
#### Features
- add git-based version history and remote sync - (0a3e98d) - 0xdev
- embed CMS assets in binary via rust-embed - (82712c3) - 0xdev
- add theme management - (af48238) - 0xdev

- - -

## 0.2.0 - 2026-02-22
### Package updates
- engine bumped to engine-0.2.0
- web bumped to web-0.2.0
### Global changes
#### Refactoring
- restructure CMS sidebar into grouped sections - (e44842e) - 0xdev
#### Miscellaneous Chores
- add dev reload script - (4a5ea14) - 0xdev

- - -

## engine-0.1.0 - 2026-02-21
#### Features
- security hardening with bcrypt auth, input validation, and response headers - (365f675) - 0xdev
- add media library and settings pages - (e879ba8) - 0xdev
- CMS admin frontend - (f377edb) - 0xdev
- add content list page, dashboard, and all-posts API - (f77d57a) - 0xdev
- scaffold Vue 3 CMS frontend in web/ - (3f0bbc0) - 0xdev
- initial sakka engine with content graph - (738deef) - 0xdev
#### Refactoring
- rename subblog to space across entire codebase - (6b0dc5c) - 0xdev

- - -

## web-0.1.0 - 2026-02-21
#### Features
- security hardening with bcrypt auth, input validation, and response headers - (365f675) - 0xdev
- add media library and settings pages - (e879ba8) - 0xdev
- CMS admin frontend - (f377edb) - 0xdev
- build post editor with CodeMirror and live preview - (b5b357a) - 0xdev
- add content list page, dashboard, and all-posts API - (f77d57a) - 0xdev
- scaffold Vue 3 CMS frontend in web/ - (3f0bbc0) - 0xdev
- initial sakka engine with content graph - (738deef) - 0xdev
#### Bug Fixes
- CMS editor defaults and styling - (c636f28) - 0xdev
#### Tests
- add Playwright E2E tests for CMS admin - (18e933d) - 0xdev
#### Refactoring
- rename subblog to space across entire codebase - (6b0dc5c) - 0xdev

- - -

## 0.1.0 - 2026-02-21
### Package updates
- web bumped to web-0.1.0
- engine bumped to engine-0.1.0
### Global changes
#### Features
- initial sakka engine with content graph - (738deef) - 0xdev
#### Bug Fixes
- cog pre-bump hook paths relative to package directory - (7f7a8ab) - 0xdev
#### Miscellaneous Chores
- gitignore local test site artifacts - (b172f8c) - 0xdev
- gitignore Playwright test output - (0ff960d) - 0xdev
- enforce LF line endings via .gitattributes - (c9f4261) - 0xdev

- - -

Changelog generated by [cocogitto](https://github.com/cocogitto/cocogitto).
