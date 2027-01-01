# Changelog

## Upgrade notes

1. Check the worker requirements below. In hub mode, let running jobs finish before upgrading. Any jobs still running at upgrade time will need a retry from the admin queue.
2. Stop every Sakka instance and any other process that writes to the site, database or media. Keep the previous binary or container image. Back up the entire site directory, including `sakka.toml`, any `.secrets.toml`, the SQLite database if used, content, custom themes and local media. Back up external media and any PostgreSQL database configured by `DATABASE_URL` separately.
3. Start the new version. Check the home page, navigation, a private draft and an existing media URL. Try uploading an image and building the site.

**Rollback** returns the site to the time of the backup. Changes made since then will be missing. The previous binary cannot open the migrated database. Stop all instances and other writers again. Keep the upgraded data separately and restore the matching pre-upgrade site and media into empty locations. For PostgreSQL, restore into an empty database. Point the previous version at the restored site, database and media, then start it and repeat the checks.

- The site home is edited as a Portal document, with a draft and Publish, like a space Portal. Its sections are converted from the old home settings on first start.
- Custom `home.html` theme overrides are no longer used. The engine renders the home's page title, body class, canonical link, `og:` tags and the `article.page` wrapper around its sections, with no page heading; a theme's `section_page.html` and `page.html` no longer change them. The home still sits inside the theme's `base.html`; a theme whose `base.html` has no `title`, `body_class`, `head` or `content` block keeps rendering its home through its own `section_page.html`.
- The home's markup changed: `.home` and its `div.section-wrap` children are now `article.page > .page-content > #home-portal.section-page` with one `section.page-section` per section (it keeps the `section-wrap` class), text blocks use `page-prose` instead of `home-text`, and hero anchor ids changed. Update custom CSS that targets the old structure.
- Values the conversion cannot keep, such as a `sticky_height` that is not a valid size, are dropped, and the server log lists each one as a warning on that first start.
- Image uploads now need the isolated worker process, so a host without it answers 503 to image uploads, as it already does to SVG uploads. Site builds now fail there too, including builds where every post is cached, because the site card is always drawn in the worker. The worker needs Linux 6.12 or newer, so hosts on an older kernel are affected, including Debian 12, Ubuntu 22.04, Ubuntu 24.04 with its standard kernel and RHEL 9.
- Submit keys created before this release now reach only what their owner can read: the lowest-id site admin, or only public and unlisted spaces when the install has no site admin. A script that sends jobs for a private space is refused until the key's owner has a role in that space. Deleting a key's owner revokes the key. List keys with `sakka baitai-key list`; change a key's owner or scope with `sakka baitai-key set-scope`.
- Creating a submit key needs `--owner` and one of `--space`, `--all-spaces` or `--instance-media`; a key reaches only media its owner can read.
- Resubmit queued encoding jobs created before source-bound worker capabilities were introduced. Use Retry in the admin queue for failed jobs whose originals are unchanged.
- Existing sites keep their upload destination. An operator can select **Make default** on a loaded destination to redirect new uploads immediately. Existing files and space URLs stay unchanged. Restart Sakka after adding or editing a storage definition.
- Uploads in a space now go to the storage chosen on the space's page. Check that choice for private spaces. Making a space private in its settings removes a storage chosen for it, unless that is a local storage.
- Cover images and cover videos uploaded in a space's settings are now stored in that space. Older covers are in the shared media folder, where anyone with the link can open them. For a private space, upload the cover again and delete the old file.
- Before removing a destination, make sure another working destination is the upload default. Move the files and reassign every space that uses the old destination. If the default is unavailable, choose another default or select a working destination for the upload. After an upload conflict, check the destination and file list before retrying.
- Historical content audit records without recorded ownership remain available through local database access; web audit lists show only records with verified scope.

- Private-content investigations require an exact item URL and a recorded reason. Access is read-only, expires within one hour, and is visible to the space's administrators after it ends.
- Operator permissions are assigned locally with `sakka operator grant USERNAME`. Existing administrators are not automatically operators. Code, login-provider and storage configuration require operator permission.
- Disabling an account signs the person out and revokes their personal API tokens, submit keys and worker tokens. Posts the account scheduled are not published until someone schedules them again. Re-enabling the account requires a fresh sign-in and new tokens for any integrations that used them. Only an operator may enable or disable another operator's account.
- The first start cancels a schedule when the same or newer text of that article was already published from the editor. Before this release such an article was published a second time at the scheduled time.
- Reload every editor tab that was open during the upgrade.
- Web administrators can no longer reset another user's password. Users can change their own password; password-only accounts that lose access require local recovery with `sakka reset-password USERNAME`.
- Administrators signing in from outside localhost must sign in again with TOTP. Sessions created before this release record no second factor.
- Requests that a reverse proxy passes on with a forwarding header, such as `X-Forwarded-For`, no longer count as local. With a proxy on the same server, the firewall and the internet sign-in policy now apply to its visitors.
- An administrator without a second factor can no longer sign in through such a proxy. Stop Sakka and run `sakka setup totp USERNAME` on the server to set one up. The README has the commands for containers.
- On Windows and macOS, Sakka no longer runs `ffmpeg` and `ffprobe` on uploaded videos, because it cannot confine them there. New videos get no thumbnail. To allow the tools for trusted uploads, set `SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS=1` for the server and restart it.
- Through such a proxy, the token from `sakka token generate` no longer works, and neither do administrators' API tokens made without a second factor. Use them from localhost, or make a new API token after signing in with a second factor.
- A development server without an instance token asks for a sign-in, unless you open it at `localhost` or another loopback address. Anywhere else, creating the first administrator needs a setup token.
- The Ansible role runs Sakka on its own Podman network, `10.89.244.0/24`. The next run restarts Sakka once. If the server already uses that address range, the run stops before it changes Sakka. Set `sakka_network_subnet` and `sakka_network_gateway` then. Sakka can no longer reach containers on other Podman networks, such as a mail server. Connect such a container to the network `sakka` as well, and use its address there.
- When Sakka stops, it lets open requests finish for up to 35 seconds, but Podman and Docker end a container after 10. If you start the container yourself, add `--stop-timeout 40` to `podman run` or `docker run`. The Ansible role now sets this, and its next run restarts Sakka once.
- On servers set up with the Ansible role, every local account could read `/var/lib/sakka/<instance>/site`, with the storage keys and sign-in secrets in `.secrets.toml`. The role's next run closes the folder to all accounts but root and Sakka's own. If other people have accounts on the server, replace those keys and secrets.
- Share links to private posts last at most 30 days. A link also ends when the account that made it is disabled, deleted or loses its administrator role. Links made before the upgrade keep working until they expire. To end all links of a post now, send `POST /api/admin/posts/SPACE/CATEGORY/POST/share/revoke` as an administrator. Check the address first: the answer is the same when no such post exists.
- Invitations bound to an OAuth or EUID identity no longer work, because registration cannot check the identity. The upgrade ends the open ones. Send a link or an email invitation instead.
- Posts lose inline styles that can place content outside the post, such as `position` and negative margins, at the next site build. Colours, text styles, spacing and the size of images and videos stay. A theme with a stylesheet of its own must add `.post-body { clip-path: inset(-1.25rem -100vmax -1.25rem -1.25rem); }`, so that a post cannot cover the page around it.
- Sakka no longer starts when `.secrets.toml` exists but cannot be read. The error names the file.
- Only the account that runs Sakka can now read `.secrets.toml` and the databases `sakka.sqlite` and `firewall.sqlite`. Before, other accounts on the server could read them, unless the site folder was closed to them. The first start changes existing files. If it cannot change one, the server log names it. A secret typed into `sakka.toml` stays readable there until Sakka next saves its settings. Run `sakka` commands, and backups that copy these files, as the account that runs Sakka or as root. If that account belongs to a rootless container, use `podman unshare`. Access through the group of a file is removed at each start. A `.secrets.toml` that is a mount of its own can no longer be saved from the command line. Mount the folder it is in instead.
- A `sakka` command that root runs in a site of another account now runs as that account, and says so. It can no longer use files that only root can open, such as an output folder of root. `sakka serve` still runs as the account that starts it. In a container that does not let root change accounts, the command stops with an error. If root runs the server there, start it once first. In an empty folder that start fails, but root's commands work after it. If another account runs the server, run the command as that account.
- Build hooks have no terminal when root builds a site of another account. They cannot ask for input. Ctrl+C stops Sakka but not the hook. Wait until the hook has ended before you build again, because the next build deletes the files it works on. A program that a hook leaves running must write its output to a file. Otherwise it stops at the first line it prints after the build, and the build still reports success.
- Before the first start of a site, run `sakka` commands as the account that will run the server. Some commands of other accounts are refused then, because the server could not open what they make. The error says what to do. If an account other than root runs Sakka and root ran commands in the site with an earlier version, files of root can be left there. Give the whole site folder to that account: `chown -hR ACCOUNT SITE_FOLDER`. If root runs Sakka in a folder of another account and a command of root fails there with "Permission denied", give the folder to root. Root then follows every link in it, so look at the links first with `find SITE_FOLDER -type l -ls`, and delete those you did not make. Then run `chown -hR 0 SITE_FOLDER`.
- If people you do not trust have accounts on the server and could open the site folder, replace the secrets they could read: the Git token, the tokens of all Git remotes, the S3 keys, the OIDC client secrets, and the AbuseIPDB and CrowdSec keys. The files also hold authenticator secrets and the hashes of passwords and of the API token. Set up the authenticators again with `sakka setup totp USERNAME`, and change the passwords. If the site has an API token, run `sakka token generate` and restart Sakka, also when Sakka generated the old token. Its hash signs the share links, so whoever read it can make links to private posts. After the restart, no existing share link works any more, and scripts need the new token.
- In `theme.toml`, `tokens` must name a file inside the theme's folder and `inherits` the name of another theme. A theme that points anywhere else cannot be used until that is changed.
- Spaces, categories, posts and pages cannot be named after a Windows device, such as `con` or `nul`. The site build leaves out stored spaces, categories and posts with such a name. Rename them. A stored page with such a name still stops the build until it is deleted.
- After ten wrong instance tokens from one address, Sakka answers with 429 and allows one more attempt every 90 seconds. Update scripts that still send an old token.
- Menu links must be a path on the site or start with `https`, `http`, `mailto` or `tel`. Other links stay until the menu is next saved, which is then refused.
- `sakka init` in the folder of an existing site no longer replaces `sakka.toml`, the example and the themes `codex`, `editorial` and `terminal`. It still replaces the theme `vanilla-base`, the built-in addons and `sakka.typ`. It stops with an error if something it replaces is a link, or if `--name` differs from the `title` in `sakka.toml`.
- To update the theme `codex`, `editorial` or `terminal` in an existing site, work as the account that runs Sakka. Run the new version's `sakka init` in an empty folder. If you made card or section styles for the theme in the admin, open the theme's `theme.toml` in your site. Copy each block from a line that starts with `# >>> sakka-` to the matching `# <<< sakka-` line, once, to the end of the same file in the new folder. Then copy the new files over the old ones, for example with `cp -R NEW_FOLDER/themes/codex/. SITE_FOLDER/themes/codex/`, and build the site again. Keep the other files in the theme's folder, such as uploaded fonts. The copy replaces your other changes to the theme's own files. Values set in the theme editor stay.
- A cover image in an imported post bundle must be in the media library before the import.

All notable changes to this project will be documented in this file. See [conventional commits](https://www.conventionalcommits.org/) for commit guidelines.

- - -
## 1.0.0-rc.31 - 2027-01-01
#### Features
- (**media**) say at start that video previews are off - (7334a5c) - 0xdev
- (**web**) say when another user is signed in - (f8097b1) - 0xdev
- accept GitHub's result as the release check - (5ba5815) - 0xdev
#### Bug Fixes
- (**api**) end the queue's event stream when the server stops - (13ddaa6) - 0xdev
- (**build**) keep root's terminal from the hooks of another account - (9f73433) - 0xdev
- (**cli**) name the lock file that cannot be opened - (ac9065a) - 0xdev
- (**cli**) run root's commands as the account of the site - (9d098ce) - 0xdev
- (**cli**) refuse links in the places that init writes to - (18a5673) - 0xdev
- (**cli**) write a site name with quotes as valid TOML - (f0ce597) - 0xdev
- (**cli**) keep the files of a site when init runs again - (cd52cae) - 0xdev
- (**config**) save sakka.toml again when it is a pipe or a device - (99f2c61) - 0xdev
- (**config**) keep root from following links of other accounts - (4142508) - 0xdev
- (**config**) close .secrets.toml to other accounts - (f6a715e) - 0xdev
- (**config**) keep a secret typed into sakka.toml when its save fails - (828ccfb) - 0xdev
- (**db**) queue the remaining records of a site build - (d80f575) - 0xdev
- (**db**) close the SQLite databases to other accounts - (4ce16ad) - 0xdev
- (**db**) queue the writes of a site build - (c665228) - 0xdev
- (**db**) queue content writes with the other SQLite writers - (a50089c) - 0xdev
- (**deploy**) accept -e sakka_skip_runtime=false - (c1c51d7) - 0xdev
- (**deploy**) leave Sakka stopped on a server that got no token - (69eb808) - 0xdev
- (**deploy**) close the site folder to other accounts on the server - (83ce597) - 0xdev
- (**deploy**) show a new API token before Sakka starts again - (abff46b) - 0xdev
- (**deploy**) let open requests finish when the container stops - (82ea8c4) - 0xdev
- (**deploy**) leave the site to the container's user on later runs - (6e6f478) - 0xdev
- (**deploy**) give Podman user IDs for the Sakka container - (fdc8ec3) - 0xdev
- (**engine**) make room for 4096 connections on systemd's file limit - (2b0507f) - 0xdev
- (**web**) let "Try again" ask again after signing in - (b195498) - 0xdev
- (**web**) remove unsaved notes and wiki text at sign-out - (e944712) - 0xdev
- (**web**) name the page's user in every request - (fd7a541) - 0xdev
- (**web**) fetch the queue again when its event stream is back - (1f3e93b) - 0xdev
- (**web**) open the queue's event stream again after an error answer - (4a62306) - 0xdev
- leave links into private spaces out of public pages and exports - (905d10c) - 0xdev
- accept only the known database beside GitHub's checks - (615657b) - 0xdev
- examine the variables and containers of GitHub's checks too - (4e51edd) - 0xdev
- put back the files a local release check changed - (0c7a3e1) - 0xdev
#### Documentation
- (**changelog**) correct the upgrade note on readable secrets - (cdf0799) - 0xdev
- give the readable site folder its own upgrade note - (a779407) - 0xdev
#### Tests
- (**api**) fail the crash tests when the author stops saving - (d414551) - 0xdev
- (**api**) save every post before the delete of the crash tests - (0f0a949) - 0xdev
- (**auth**) let the sign-in provider of the tests read the whole request - (bef31de) - 0xdev
- (**builder**) accept custom CSS that is written before the first poll - (ea34c77) - 0xdev
- (**deploy**) cover how the role makes and replaces the API token - (ccd0d3a) - 0xdev
- (**deploy**) check that Podman keeps its range of user IDs - (2124a5b) - 0xdev
- (**deploy**) let the Ansible role's Molecule test start - (9c20141) - 0xdev
- (**media**) fail when a video tool starts outside an upload - (b2203db) - 0xdev
- (**web**) open the preview before checking its stored copy - (8f0eddd) - 0xdev
- (**web**) choose files only when the Media page takes them - (75c06aa) - 0xdev
- run the s3 tests apart from the other binary tests - (eb9ca8b) - 0xdev
#### Continuous Integration
- retry a stalled download and find every s3 test - (9ac41ad) - 0xdev
- split the longest Windows job and make its downloads safer - (c673e69) - 0xdev
#### Refactoring
- (**content**) move the reading of space settings out of the graph - (39772d6) - 0xdev
- (**engine**) wait for the stop signal in one way - (db097a7) - 0xdev
- (**engine**) name the stop signal after what it does - (12d648b) - 0xdev
#### Miscellaneous Chores
- merge 1.0.0-rc.30 into the next release - (11d9dda) - 0xdev
#### Style
- (**themes**) join two rules for the post body - (993c4de) - 0xdev

- - -
## 1.0.0-rc.30 - 2027-01-01
#### Features
- (**api**) page visible log entries across four sources - (20fbf13) - 0xdev
- (**api**) read and edit media alt text, caption and focal point - (68b9c4b) - 0xdev
- (**api**) say which backends are loaded and guard migrations - (83b20a5) - 0xdev
- (**api**) list media backends waiting for a restart - (32698b4) - 0xdev
- (**api**) name the default backend in the media backend list - (b18c7e6) - 0xdev
- (**api**) recheck the route's authority inside the write it commits - (bccc537) - 0xdev
- (**auth**) apply the network policy to every authenticated request - (4bf17df) - 0xdev
- (**auth**) mint API tokens through the admission module - (d80a61e) - 0xdev
- (**auth**) admit accounts through the admission module - (df1a061) - 0xdev
- (**auth**) admit sessions through one checked insert - (a6b1ebe) - 0xdev
- (**backend**) report upload usage and set per-account allowances - (1dc8302) - 0xdev
- (**backend**) refuse uploads over the upload limits - (d454a59) - 0xdev
- (**baitai**) act on a hub job only while the hub runs it - (5587f90) - 0xdev
- (**baitai**) mint media capabilities per claim - (1f013b1) - 0xdev
- (**baitai**) act on a job only through a live claim - (e2939d6) - 0xdev
- (**baitai**) admit every job under a rechecked authority - (222a0e1) - 0xdev
- (**ci**) fetch locked dependencies once per workflow - (27c3789) - 0xdev
- (**ci**) prepare locked Cargo sources for offline build jobs - (38f1d9f) - 0xdev
- (**ci**) let a test run take a share of the CPUs as workers - (17e9ea6) - 0xdev
- (**ci**) run the binaries' unit tests in module groups - (99fb51c) - 0xdev
- (**content**) fall back to library alt text and apply focal points - (a6fc7d7) - 0xdev
- (**db**) page and filter administrative logs by time and key - (6e4acc1) - 0xdev
- (**db**) refuse narrowing a kind while files carry several of its tags - (39c7929) - 0xdev
- (**db**) fall back to English tag and kind names - (38876a6) - 0xdev
- (**db**) tag list reads, and writes only through Authorized - (3488347) - 0xdev
- (**db**) tag list ownership, offers, Rating and media tags - (7d9e621) - 0xdev
- (**db**) edit kinds and tags, merge and delete tags - (378ff00) - 0xdev
- (**db**) store Ribotag vocabularies in sakka's tables - (b3f9572) - 0xdev
- (**db**) tag list tables - (3c4f977) - 0xdev
- (**db**) enforce upload cap and allowance when reserving an upload - (30cfafd) - 0xdev
- (**db**) store per-account upload allowances - (6c5e2d4) - 0xdev
- (**db**) keep a record of every job a remote hub runs - (2063130) - 0xdev
- (**db**) record second factors and invitation issuers - (daf02f7) - 0xdev
- (**editor**) read the decorative argument of media calls - (d1dc0c3) - 0xdev
- (**engine**) count the posts and drafts a category delete moves - (af4c81e) - 0xdev
- (**engine**) make the private files of a space public with the space - (8e8ebc1) - 0xdev
- (**engine**) add `sakka setup totp USERNAME` - (65866c3) - 0xdev
- (**engine**) remove a file only while it holds the checked text - (38125cb) - 0xdev
- (**engine**) tell whose text the file of a withdrawn post holds - (562265d) - 0xdev
- (**engine**) remove a file only while it holds the checked text - (3f13899) - 0xdev
- (**engine**) tell whose text the file of a withdrawn post holds - (d6d1d7e) - 0xdev
- (**engine**) store a save only while the post is what it expects - (1a82e61) - 0xdev
- (**engine**) end a category delete batch after 500 ms - (c367328) - 0xdev
- (**engine**) let a blocked publish time be confirmed - (8791eaf) - 0xdev
- (**engine**) stop, resume or keep a category delete - (de51e6d) - 0xdev
- (**engine**) say when a post can be changed only in part - (65f4e7f) - 0xdev
- (**engine**) list blocked posts of others for administrators - (442d726) - 0xdev
- (**engine**) filter and count posts with a blocked schedule - (c496ce8) - 0xdev
- (**engine**) tell when the schedule of a post is blocked - (5c9a9d8) - 0xdev
- (**engine**) let pages play videos from the S3 storages - (5f41d4f) - 0xdev
- (**engine**) finish large category deletes in the background - (e30a71b) - 0xdev
- (**engine**) require fresh sign-in after account access changes - (1edfd43) - 0xdev
- (**engine**) persist account access and revoke personal credentials - (2b92b55) - 0xdev
- (**engine**) answer a large category delete once its first batch is done - (c5ff7d8) - 0xdev
- (**engine**) move a category's posts one bounded batch at a time - (3d07f66) - 0xdev
- (**engine**) carry category records in bounded batches - (cc33f5e) - 0xdev
- (**engine**) store category deletes as jobs - (6e832f9) - 0xdev
- (**engine**) leave the files' own tags out of their tag options - (861205f) - 0xdev
- (**engine**) change a tag's aliases and implications in one update - (6bccc7d) - 0xdev
- (**engine**) tag list pages and the list editor - (8832870) - 0xdev
- (**engine**) read and edit a media file's tags - (ca82e57) - 0xdev
- (**engine**) mark the spaces count field as optional in the editor catalog - (b29bd70) - 0xdev
- (**engine**) move home.sections into the home Portal at startup - (c80ce5c) - 0xdev
- (**engine**) build the home from the published home Portal - (509cc40) - 0xdev
- (**engine**) draw social cards in the confined worker - (2f6a57b) - 0xdev
- (**engine**) make WebP variants in the confined worker - (b47f34e) - 0xdev
- (**engine**) clean uploaded images in the confined worker - (541dc17) - 0xdev
- (**engine**) add raster upload and social card worker pools - (ffd976e) - 0xdev
- (**engine**) clean images and draw social cards in the worker - (c5deb1d) - 0xdev
- (**engine**) add raster request frames to the worker protocol - (d4e6b55) - 0xdev
- (**firewall**) share one firewall decision behind a writer lock - (acb692b) - 0xdev
- (**media**) report free space on local backends - (f3d95a6) - 0xdev
- (**og**) crop social card covers around the focal point - (a57aba6) - 0xdev
- (**sakka**) record media.move for each file a bulk move moves - (69be046) - 0xdev
- (**sakka-content**) render the home head from an engine template - (3034b8d) - 0xdev
- (**sakka-content**) render the home Portal as a section page - (4c6329d) - 0xdev
- (**sakka-content**) add the home Portal draft and legacy conversion - (5ecbd36) - 0xdev
- (**sakka-content**) accept em as a section scroll distance - (e011e3f) - 0xdev
- (**sakka-content**) let a spaces section list every public space - (ca7d6ca) - 0xdev
- (**sakka-db**) store alt text, caption and focal point per media item - (1b48c9c) - 0xdev
- (**sakka-db**) convert the legacy home setting without writing - (98f3dd0) - 0xdev
- (**sakka-db**) publish the home Portal through the publication queue - (be9ece7) - 0xdev
- (**sakka-db**) add the home Portal table and publication kind - (d4d2b09) - 0xdev
- (**scripts**) require a local release check for every push of main - (dd4f9f1) - 0xdev
- (**themes**) position cover-fitted images at their focal point - (9c61dbb) - 0xdev
- (**web**) name the drafts a category delete moves to General - (ac29d13) - 0xdev
- (**web**) load and navigate Logs pages from the server - (39e2c15) - 0xdev
- (**web**) ask about private files when a space stops being private - (f428341) - 0xdev
- (**web**) say whenever a schedule has older text than the draft - (f4fe96e) - 0xdev
- (**web**) show a category delete's progress on its row - (58ba460) - 0xdev
- (**web**) publish and schedule hidden wiki pages and notes - (671e45e) - 0xdev
- (**web**) draw post status labels without a dot and Published as text - (121e109) - 0xdev
- (**web**) show a blocked schedule in the Markdown editor - (44a0597) - 0xdev
- (**web**) show, filter and count posts with a blocked schedule - (919d38b) - 0xdev
- (**web**) warn when files go to S3 storage - (790d9f0) - 0xdev
- (**web**) name the account on its own line in access dialogs - (28e68d1) - 0xdev
- (**web**) disable and re-enable accounts from Users - (aabfa96) - 0xdev
- (**web**) choose upload storage and handle stale selections - (c56c06d) - 0xdev
- (**web**) tags tab in media details - (1d6ffb7) - 0xdev
- (**web**) tag list pages and the list editor - (d2c04b3) - 0xdev
- (**web**) kind colours from the mood-web colour engine - (5147012) - 0xdev
- (**web**) copy library alt text on insert and mark images decorative - (f872ae4) - 0xdev
- (**web**) show media details in the space media view - (7d45d69) - 0xdev
- (**web**) edit alt text, caption and focal point in media details - (b012f82) - 0xdev
- (**web**) offer Try again when the sign-in check fails - (ac6ca7f) - 0xdev
- (**web**) record why the signed-in user check gave no answer - (426770e) - 0xdev
- (**web**) mark backends waiting for a restart in the migration pickers - (59fda60) - 0xdev
- (**web**) mark media backends waiting for a restart - (8c129a8) - 0xdev
- (**web**) edit the home Portal with drafts in the document workspace - (5fb00c2) - 0xdev
- (**web**) fold the admin rail and tabs into one menu on phones - (4cba041) - 0xdev
- (**web**) list pages in the shared table with tabs - (43af7c0) - 0xdev
- (**web**) list spaces in the shared table - (e7e2602) - 0xdev
- (**web**) let useLocationFilter show display names for its options - (0e40fcb) - 0xdev
- (**web**) lay out the new remote and new backend forms as settings rows - (65d4fbe) - 0xdev
- (**web**) lay out the remote and storage forms as settings rows - (3bc04a7) - 0xdev
- (**web**) add a row menu built on the mood-web menu button - (b69ea47) - 0xdev
- (**web**) add a date filter select with a keyboard-reachable custom range - (97dfb74) - 0xdev
- (**web**) add a shared TabBar and use it on Encoding and Firewall - (390245e) - 0xdev
- (**web**) ship the licences of bundled third-party code - (846baa2) - 0xdev
- (**web**) show upload usage and refusals in the media browser - (e265658) - 0xdev
- (**web**) show upload usage in the /write image dialog - (16f80a0) - 0xdev
- (**web**) report upload limits through the editor host - (db1a5e1) - 0xdev
- (**web**) show upload usage in the media library and storage widget - (26620e1) - 0xdev
- (**web**) show upload usage and set allowances on the users page - (2b83bfe) - 0xdev
- (**web**) add upload limit settings - (df2b962) - 0xdev
- ask before making a space private that has files on S3 - (4644141) - 0xdev
- expose account access controls to administrators - (6a2510f) - 0xdev
- let operators choose the default upload destination - (57d6d36) - 0xdev
- carry the published home Portal in settings exports - (4253a1d) - 0xdev
- replace the home sections API with the home Portal editor - (4627dd9) - 0xdev
- show an invalid publish time as its own post state - (75d439d) - 0xdev
- run the Vite dev server in the container - (5ce406c) - 0xdev
- add just web recipes for container installs - (4a55838) - 0xdev
- run web/ pnpm commands in a podman container - (d4f131a) - 0xdev
#### Bug Fixes
- (**api**) answer a NUL character with 400 on PostgreSQL - (5a929da) - 0xdev
- (**api**) refuse moving posts into a category the site leaves out - (dd139d5) - 0xdev
- (**api**) answer a wrong name with the reason, not a server error - (5ff0a03) - 0xdev
- (**api**) count every wrong secret in the shared budget - (e891b1a) - 0xdev
- (**api**) take a post cover from the media library only - (c7c010d) - 0xdev
- (**api**) limit share links to 30 days - (d5fe5c9) - 0xdev
- (**api**) end the job event stream when access ends - (9998e91) - 0xdev
- (**api**) take theme exports as POST - (1b8879f) - 0xdev
- (**api**) recheck the operator when a theme export writes its row - (e61e938) - 0xdev
- (**api**) keep content reads from advancing the publication clock - (27d67ed) - 0xdev
- (**api**) keep the investigation issue time at or after its check - (522246f) - 0xdev
- (**api**) include the caller in the space member list - (e3e60ea) - 0xdev
- (**api**) restart the relay backoff after a stream that stayed open - (a0c33d6) - 0xdev
- (**api**) decide access from the index row when a source won't parse - (7d15e32) - 0xdev
- (**api**) filter audit, destinations, remixes and themes by reach - (8f32130) - 0xdev
- (**api**) answer a hidden post like a missing one - (d699dfa) - 0xdev
- (**api**) answer a hidden space like a missing one on every route - (b03a00b) - 0xdev
- (**api**) recheck the space rule in private trash and post access writes - (da1b645) - 0xdev
- (**api**) recheck media moves and migrations where they commit - (fb440b7) - 0xdev
- (**api**) keep previews and canary checks from writing - (b174adc) - 0xdev
- (**api**) recheck authority before ending, building and pushing - (327a144) - 0xdev
- (**api**) end statements in job attack tests for clippy 1.100 - (542a238) - 0xdev
- (**api**) reconnect when the hub event stream goes silent - (8766fff) - 0xdev
- (**api**) give up on a hub event stream that never answers - (ccfc997) - 0xdev
- (**auth**) store the signature counter of a passkey - (9604da0) - 0xdev
- (**backend**) check source access before answering for a baitai job - (5330e61) - 0xdev
- (**backend**) refuse a publish time that is not a time - (37f8c4e) - 0xdev
- (**backend**) filter posts not yet due in the destination query - (9d39e93) - 0xdev
- (**backend**) act on hub job capabilities only with the current claim - (e74157a) - 0xdev
- (**backend**) name the unit in the default allowance minimum error - (7f126d8) - 0xdev
- (**backend**) refuse a default allowance below 1 MB - (290add0) - 0xdev
- (**backend**) show the site's upload totals only to admins - (31f4775) - 0xdev
- (**backend**) round the used figure down in upload refusals - (925dd2d) - 0xdev
- (**backend**) check the floor before reading a migration source - (280cfce) - 0xdev
- (**backend**) read upload limits when the first new file needs them - (a9ef374) - 0xdev
- (**backend**) stop the record delete test racing the builder - (9168865) - 0xdev
- (**baitai**) give up on a byte transfer that never finishes - (a5ddf9f) - 0xdev
- (**baitai**) give up on job-plane calls that never answer - (1cc8c0a) - 0xdev
- (**builder**) draw only covers anonymous readers can open - (c398f84) - 0xdev
- (**builder**) draw a card whose stored warning entry is refused - (e56ffbe) - 0xdev
- (**builder**) harden the social card store against links - (57c1729) - 0xdev
- (**builder**) keep social cards across builds - (a2b4d5e) - 0xdev
- (**ci**) copy each step before the local release check changes it - (db4068f) - 0xdev
- (**ci**) size the PostgreSQL test database for eight fixtures - (6364d13) - 0xdev
- (**ci**) require only the space a release check run adds - (bbea19f) - 0xdev
- (**content**) leave characters XML forbids out of feeds - (4ecca3d) - 0xdev
- (**content**) keep what a post draws inside the post - (cf8f255) - 0xdev
- (**content**) refuse a secrets file that cannot be read - (3d856a2) - 0xdev
- (**content**) JSON-encode the BlogPosting structured data - (673e778) - 0xdev
- (**content**) write the site language into <html lang> - (513cdb8) - 0xdev
- (**content**) draw transparent social card covers over the theme - (b19c486) - 0xdev
- (**content**) keep social card text readable on any theme - (cfde5bd) - 0xdev
- (**db**) lock a publication's space before the rows it changes - (6113e55) - 0xdev
- (**db**) skip accounts in use when expired sessions are removed - (7ba3801) - 0xdev
- (**db**) move an already allowed address off the blocklist - (36f5cef) - 0xdev
- (**db**) record failed and canceled encoding job end times - (916f817) - 0xdev
- (**db**) take the publication queue before an invitation changes its space - (c182f2e) - 0xdev
- (**db**) list the drafts that use a file without locking their spaces - (f661557) - 0xdev
- (**db**) let a git remote be deleted while a file is moved - (bbf0e64) - 0xdev
- (**db**) lock the space before a tag list offered to it - (2897bdf) - 0xdev
- (**db**) settle the replaced schedule when a post is published - (ee8b0be) - 0xdev
- (**db**) name the schedule version in the refusal of a bad one - (a0dd8c0) - 0xdev
- (**db**) end the schedule of a post that has been published - (f2ef0a8) - 0xdev
- (**db**) refuse a publish time while the post is being published - (14174dd) - 0xdev
- (**db**) hand over every list another space uses on space delete - (65d1914) - 0xdev
- (**db**) let a restore write tag list ids - (73a6231) - 0xdev
- (**db**) keep in-memory test databases on their one connection - (352ad00) - 0xdev
- (**db**) match the content parser's time grammar in SQL - (d6011c6) - 0xdev
- (**db**) list and count posts by the shared publication rule - (ab108ed) - 0xdev
- (**db**) compare publication times in any offset without failing - (636df63) - 0xdev
- (**db**) keep characters outside ASCII in SQLite statements - (6fce811) - 0xdev
- (**db**) lock an upload's owner and requester lowest id first - (57acf35) - 0xdev
- (**db**) lock the audited account first in media claim transactions - (da78d77) - 0xdev
- (**db**) queue audit::log behind other writers - (0696415) - 0xdev
- (**db**) lock a token's owner before deleting the token - (754230e) - 0xdev
- (**db**) hide managed documents from callers who are not their owner - (318d7a1) - 0xdev
- (**db**) narrow submit keys issued before the upgrade to their owner - (17930f4) - 0xdev
- (**db**) keep posts and clear their author when an account is deleted - (de3e866) - 0xdev
- (**db**) escape the backslash in the job space backfill pattern - (f6314d6) - 0xdev
- (**deploy**) check that the Sakka network is isolated - (e605b66) - 0xdev
- (**deploy**) say where the instance token works - (5fd1d30) - 0xdev
- (**deploy**) keep the instance token out of the system journal - (8db6e2c) - 0xdev
- (**deploy**) check Sakka's network before changing the server - (d3254a2) - 0xdev
- (**deploy**) give Sakka the visitor's address behind Caddy - (3808b91) - 0xdev
- (**deps**) update git2 to 0.22.0 for RUSTSEC-2026-0706 - (d57be7f) - 0xdev
- (**deps**) update ammonia to 4.1.11 for RUSTSEC-2026-0716 - (5f9ff7f) - 0xdev
- (**deps**) update git2 to 0.22.0 for RUSTSEC-2026-0706 - (8a42bea) - 0xdev
- (**deps**) move the cargo-cyclonedx tool lockfile off yanked serde - (76dbf29) - 0xdev
- (**deps**) move the cargo-vet tool lockfile off yanked serde 1.0.229 - (c6cfb48) - 0xdev
- (**deps**) update serde_json to 1.0.157 - (8d0a6d6) - 0xdev
- (**deps**) update pin-project-lite to 0.2.19, the only unyanked release - (ea0400b) - 0xdev
- (**deps**) update ws and minimatch for four npm advisories - (5559816) - 0xdev
- (**deps**) update cross-spawn and glob for two npm advisories - (5e99cbd) - 0xdev
- (**deps**) update cookie to 0.18.3 for RUSTSEC-2026-0594 - (fc2e98b) - 0xdev
- (**engine**) keep public pages open when a moved post was never public - (0453d14) - 0xdev
- (**engine**) export the category deletion count type to tests only - (0949be8) - 0xdev
- (**engine**) find scheduled posts behind a linked content folder - (a535c70) - 0xdev
- (**engine**) bound a log list by the newest event its reader may see - (c0a1a3e) - 0xdev
- (**engine**) refuse a NUL character in log searches and cursors - (3567c8f) - 0xdev
- (**engine**) limit how long the logs wait for the encoding hub - (82f161a) - 0xdev
- (**engine**) run local video tools unasked only where they can be confined - (bd4d8f5) - 0xdev
- (**engine**) return saved settings without rejoining the write queue - (e46fb87) - 0xdev
- (**engine**) keep idle schedule checks off the write lock - (7b8381a) - 0xdev
- (**engine**) reset job progress when a worker starts an attempt - (c8d1215) - 0xdev
- (**engine**) require host opt-in for unsandboxed video tools - (aca2e57) - 0xdev
- (**engine**) read extended attributes on overlayfs - (2c5ce89) - 0xdev
- (**engine**) see publish times that were changed in the file - (0d88d15) - 0xdev
- (**engine**) show every post once its publish time has passed - (706e09a) - 0xdev
- (**engine**) build the site when a wiki page or note is due - (0194684) - 0xdev
- (**engine**) write file counts in media errors as words - (d98a418) - 0xdev
- (**engine**) repeat builds that fail before they render - (5494aba) - 0xdev
- (**engine**) request no extra build for a refusal while one runs - (b025388) - 0xdev
- (**engine**) repeat every build that could not start - (3d4a6b1) - 0xdev
- (**engine**) clear partial copies before the next build starts - (b343f54) - 0xdev
- (**engine**) build waiting publications after a build that could not start - (50122e8) - 0xdev
- (**engine**) hold only the names of files the caller may move - (36d2a0f) - 0xdev
- (**engine**) request a build when a category delete waits for one - (3594718) - 0xdev
- (**engine**) keep a withdrawn post off the site on a category delete - (3535aaa) - 0xdev
- (**engine**) report a failed authenticator lookup at passkey sign-in - (0aae12f) - 0xdev
- (**engine**) end `sakka setup totp` on Ctrl+C in a container - (e1260ee) - 0xdev
- (**engine**) treat API tokens alike without an instance token - (ad3ead7) - 0xdev
- (**engine**) warn when trusted_proxies has only unusable entries - (d4a2a16) - 0xdev
- (**engine**) keep admin settings from accounts on a development server - (b6dfaaa) - 0xdev
- (**engine**) open a development server only at a loopback name - (656508e) - 0xdev
- (**engine**) say what to do while a post is being published - (611df2b) - 0xdev
- (**engine**) build what a due post waits for - (e9696f6) - 0xdev
- (**engine**) tell when too many posts wait to be published - (c181d7a) - 0xdev
- (**engine**) keep a withdrawn post hidden after an edit of its file - (95c8f6e) - 0xdev
- (**engine**) restore a withdrawn post from the Trash as a draft - (49cf330) - 0xdev
- (**engine**) replace the public file of a withdrawn post in any place - (dc4edfa) - 0xdev
- (**engine**) keep a withdrawn post hidden when it is moved - (fcc2abb) - 0xdev
- (**engine**) show a withdrawn post as the draft that it is - (c012ce7) - 0xdev
- (**engine**) request the build that a refused action waits for - (f7b78cf) - 0xdev
- (**engine**) refuse every edit of a withdrawn post by its file - (19e174c) - 0xdev
- (**engine**) set up TOTP on a site with a colon in its title - (b06b16b) - 0xdev
- (**engine**) warn when a public site names no trusted proxy - (609f2bc) - 0xdev
- (**engine**) keep unpublished themes from signed-in accounts - (7574f8f) - 0xdev
- (**engine**) never treat a proxied request as local - (28fc47f) - 0xdev
- (**engine**) give every migration failure a plain reason - (6613316) - 0xdev
- (**engine**) refuse a passed time in a block editor schedule - (2bf39a8) - 0xdev
- (**engine**) keep a rename and a publication of the same file apart - (6594d05) - 0xdev
- (**engine**) read forwarded headers that are not valid text - (035a2a9) - 0xdev
- (**engine**) save the text of a post whose first publication failed - (ef04efb) - 0xdev
- (**engine**) save only the text while a post is being published - (29f3946) - 0xdev
- (**engine**) request the build that a refused edit waits for - (adc36dd) - 0xdev
- (**engine**) keep a withdrawn post off the site after a failed build - (8a82e76) - 0xdev
- (**engine**) say why a file was not migrated in plain words - (4b444f2) - 0xdev
- (**engine**) refuse a quick edit while a post is being published - (7035ce3) - 0xdev
- (**engine**) publish from the list no wider than the list shows - (6ec7d88) - 0xdev
- (**engine**) widen the visibility of a draft only when asked to - (7a2a24d) - 0xdev
- (**engine**) store nothing but text while a post is being published - (1919580) - 0xdev
- (**engine**) name the blocked time when a blocked post is saved - (697ce7b) - 0xdev
- (**engine**) name the state its sender knows when text is saved - (9d32fa6) - 0xdev
- (**engine**) publish a withdrawn post only as visible as its editor said - (3dfc4af) - 0xdev
- (**engine**) read the rest of a request that was refused early - (104a124) - 0xdev
- (**engine**) tell a save that somebody else saved the record meanwhile - (ea5dcbd) - 0xdev
- (**engine**) compare a save with the state that reading the post tells - (a2d32d0) - 0xdev
- (**engine**) name the block in the state that a save stored - (c7ae608) - 0xdev
- (**engine**) name who set the time of a post that is in the trash - (44207ba) - 0xdev
- (**engine**) keep a block when the restore makes the post a draft - (d7febb9) - 0xdev
- (**engine**) name the author of a waiting post at the upgrade - (274375a) - 0xdev
- (**engine**) refuse to schedule a post for text that is no time - (ffa4985) - 0xdev
- (**engine**) keep a schedule when its account loses no access - (1b78e27) - 0xdev
- (**engine**) let CLI commands wait for a running project write - (2f4962b) - 0xdev
- (**engine**) keep an ordinary draft private through the trash - (57d4105) - 0xdev
- (**engine**) record who made the time of a post count - (2331bc4) - 0xdev
- (**engine**) refuse to schedule a post for a time that has passed - (212ebfd) - 0xdev
- (**engine**) refuse to schedule a post that stays a draft - (345b7d1) - 0xdev
- (**engine**) block schedules of owners without access on upgrade - (e723f66) - 0xdev
- (**engine**) block a moved post with the account that set its time - (bcd9137) - 0xdev
- (**engine**) block a schedule when the account that set it loses access - (970c21e) - 0xdev
- (**engine**) refuse a time change the post list cannot make - (ba3e9dc) - 0xdev
- (**engine**) give a public upload another name than a deleted one - (dea16a8) - 0xdev
- (**engine**) keep a public upload public when it is tried again - (87139a6) - 0xdev
- (**engine**) list the links to a blocked page its administrator opens - (97d5dae) - 0xdev
- (**engine**) refuse a new time for a blocked post outside its editor - (9f37da5) - 0xdev
- (**engine**) keep a blocked post that an administrator makes a draft - (754e5a0) - 0xdev
- (**engine**) let work on stored files answer after 30 seconds - (fce8d1d) - 0xdev
- (**engine**) load pictures from storages with an http address - (49ee8f0) - 0xdev
- (**engine**) say plainly what to do after a failed upload - (9056389) - 0xdev
- (**engine**) give an upload a name nobody else has used - (d391664) - 0xdev
- (**engine**) build the post choices of a portal again - (1705784) - 0xdev
- (**engine**) delete the old versions before a new file gets its own - (38306c0) - 0xdev
- (**engine**) replace a version that an earlier file left behind - (2a3275b) - 0xdev
- (**engine**) put a refused batch back without waiting for each file - (89c6528) - 0xdev
- (**engine**) skip only the files of a storage that stopped - (98fc5ae) - 0xdev
- (**engine**) say which files of a batch were not tried - (d2ecd7d) - 0xdev
- (**engine**) keep files with only versions left over publishable - (9b78096) - 0xdev
- (**engine**) move a file without a version answered with 403 - (98f9690) - 0xdev
- (**engine**) stop a batch when its storage no longer answers - (9d6aa59) - 0xdev
- (**engine**) let the time for an S3 request grow with the file - (c469d5f) - 0xdev
- (**engine**) keep the source when a version of it cannot be read - (d16b0f0) - 0xdev
- (**engine**) keep private blocked posts from administrators - (210c1bf) - 0xdev
- (**engine**) limit what administrators change in a blocked post - (30b636a) - 0xdev
- (**engine**) free a file when an investigation read ends early - (2fb526f) - 0xdev
- (**engine**) keep a file readable when its variant gets no answer - (484b6fd) - 0xdev
- (**engine**) give large files on S3 five minutes - (0f3e95c) - 0xdev
- (**engine**) end S3 requests that get no answer - (a04bb92) - 0xdev
- (**engine**) build the reader's post lookup only for the tests - (5c46e92) - 0xdev
- (**engine**) let administrators open the blocked posts in their list - (365cb13) - 0xdev
- (**engine**) name the draft in the commit of a post that stays blocked - (ab09f30) - 0xdev
- (**engine**) end the block when a person makes the post a draft - (6b1b59d) - 0xdev
- (**engine**) keep the time of an editor post when its draft is turned off - (26e08f5) - 0xdev
- (**engine**) record the publication of a blocked post - (6ae1c99) - 0xdev
- (**engine**) leave drafts out when an author loses access - (4d46139) - 0xdev
- (**engine**) keep a blocked post blocked until its time has passed - (1d9bc85) - 0xdev
- (**engine**) keep the stored time when a draft is scheduled for it - (5714916) - 0xdev
- (**engine**) tell only the author that a schedule is blocked - (065ce11) - 0xdev
- (**engine**) answer broken and oversized uploads as client errors - (e346f09) - 0xdev
- (**engine**) build the single address range without vec! - (2626670) - 0xdev
- (**engine**) keep the time of a post its schedule did not publish - (c87e92d) - 0xdev
- (**engine**) never delete a source the destination already had - (cf8c331) - 0xdev
- (**engine**) keep a file readable when noting a leftover copy fails - (e19a26a) - 0xdev
- (**engine**) name the files a move could not put back in the log - (975662f) - 0xdev
- (**engine**) let a storage move go on when its copy is already there - (4776198) - 0xdev
- (**engine**) keep a local file readable when its move is refused - (3eb9be1) - 0xdev
- (**engine**) keep a file readable after a database error before a write - (fc9cdc0) - 0xdev
- (**engine**) leave no record of a storage copy that was deleted - (294b20a) - 0xdev
- (**engine**) keep a file public when it is renamed after a storage move - (dd65351) - 0xdev
- (**engine**) keep a file public when it is moved between storages - (dfacf44) - 0xdev
- (**engine**) put a bulk move's files back after a database error - (3c0a94b) - 0xdev
- (**engine**) refuse a media move to a name S3 cannot read back - (d07c36b) - 0xdev
- (**engine**) remember a source copy that a storage move left behind - (6080403) - 0xdev
- (**engine**) let an S3 move that wrote nothing be tried again - (0ff0851) - 0xdev
- (**engine**) free the original when an S3 move is not recorded - (340a55d) - 0xdev
- (**engine**) keep a file readable when its storage move fails - (b939956) - 0xdev
- (**engine**) save page drafts without the publication queue - (b8e89b0) - 0xdev
- (**engine**) keep a file readable when its name is uploaded again - (9c12e7c) - 0xdev
- (**engine**) keep the site open when a blocked post leaves it - (fbc8aa9) - 0xdev
- (**engine**) keep the site open when a blocked post changes - (9b60867) - 0xdev
- (**engine**) keep an investigation open when an author loses access - (891bc42) - 0xdev
- (**engine**) lock the publication queue before the user everywhere - (4ba24db) - 0xdev
- (**engine**) offer the encodes of a video with an ampersand in its name - (4142e2d) - 0xdev
- (**engine**) keep the original usable when a move on S3 cannot copy - (7e9f10d) - 0xdev
- (**engine**) delete a closed name on the storage its files are on - (300b4fc) - 0xdev
- (**engine**) block a scheduled post only when access is lost - (b9b8f63) - 0xdev
- (**engine**) delete an account without a second role cleanup - (6f98610) - 0xdev
- (**engine**) refuse uploads to a name whose files may remain - (27f9bc8) - 0xdev
- (**engine**) finish a move on S3 when the original stays - (2c9254e) - 0xdev
- (**engine**) keep a video's encodes when an operation is refused - (8f7a8f9) - 0xdev
- (**engine**) let the database choose the files on other storages - (b6870c6) - 0xdev
- (**engine**) decide a scheduled post when its author loses access - (6e5b6c4) - 0xdev
- (**engine**) encode a video again after it changes storage - (1f1749c) - 0xdev
- (**engine**) keep a video's encodes when its details change - (116e429) - 0xdev
- (**engine**) encode a video again after it is moved - (a477ee6) - 0xdev
- (**engine**) finish a move when old files cannot be deleted - (e29b441) - 0xdev
- (**engine**) keep a video's encodes when it is hidden or shown - (3b19f08) - 0xdev
- (**engine**) send parts of local media files on request - (55ea05d) - 0xdev
- (**engine**) keep the original in the sources of a video - (c2176cc) - 0xdev
- (**engine**) serve the encoded files that pages link - (0bf6287) - 0xdev
- (**engine**) give only uploads five minutes to write to S3 - (f7b0fcc) - 0xdev
- (**engine**) decide a scheduled post when its time passes - (d9a94d7) - 0xdev
- (**engine**) give a write to S3 five minutes - (44708d1) - 0xdev
- (**engine**) send each S3 request only once - (1ab5b20) - 0xdev
- (**engine**) play http page videos on http sites - (242f642) - 0xdev
- (**engine**) sign public files on a storage without an address - (fb1d5db) - 0xdev
- (**engine**) send every reader the same media policy - (bbb038b) - 0xdev
- (**engine**) return anyhow errors from the upload privacy check - (2dd0583) - 0xdev
- (**engine**) end a hanging access check on an upload after 30 seconds - (4c7c124) - 0xdev
- (**engine**) check the session before naming a stored file - (cb07bd8) - 0xdev
- (**engine**) keep a received upload in the processing queue - (ee027e7) - 0xdev
- (**engine**) let a slow storage finish an upload - (7779593) - 0xdev
- (**engine**) receive uploads outside the media folder - (abe4309) - 0xdev
- (**engine**) redirect /media to files on S3 - (851bb1d) - 0xdev
- (**engine**) fail a preview whose media cannot be looked up - (3d7ce68) - 0xdev
- (**engine**) play page videos from https addresses only - (f5e0359) - 0xdev
- (**engine**) list media from every storage in the editor - (366338e) - 0xdev
- (**engine**) hold a refused author's due post back in API reads - (1956d42) - 0xdev
- (**engine**) let slow media uploads finish without blocking others - (c006320) - 0xdev
- (**engine**) refuse submit keys for a disabled account - (3d21ae5) - 0xdev
- (**engine**) say where private files go under an S3 default - (904a817) - 0xdev
- (**engine**) match S3 images to their source line in the editor - (3e45c96) - 0xdev
- (**engine**) use the storage of background and decoration files - (d7337b9) - 0xdev
- (**engine**) link media at the storage that holds the file - (eee2971) - 0xdev
- (**engine**) write a blocked post's file text before its row - (12343ec) - 0xdev
- (**engine**) keep a refused author's scheduled post off the site - (800ffe9) - 0xdev
- (**engine**) lock storage after the worker output is read - (6b4ad89) - 0xdev
- (**engine**) retry a storage lock held for a moment - (f4e5247) - 0xdev
- (**engine**) log storage changes in the audit log - (4375d37) - 0xdev
- (**engine**) report private spaces with only disabled admins - (ef72717) - 0xdev
- (**engine**) keep private uploads off a default S3 storage - (ef4a410) - 0xdev
- (**engine**) block scheduled posts of disabled accounts - (e3676ad) - 0xdev
- (**engine**) revoke worker tokens and submit keys on disable - (67ad023) - 0xdev
- (**engine**) finish a preview's HTML off the runtime thread, in its slot - (7e71017) - 0xdev
- (**engine**) choose preview sidebars explicitly, not by the held slot - (2b5abf8) - 0xdev
- (**engine**) report when a page preview is left out for lack of a slot - (a568f40) - 0xdev
- (**engine**) keep preview slots usable after lock poisoning - (4b062f1) - 0xdev
- (**engine**) limit page previews to two per account and four total - (766cb74) - 0xdev
- (**engine**) resolve older space media by exact filename - (a27bba3) - 0xdev
- (**engine**) release CLI source locks when the writer finishes - (f37a779) - 0xdev
- (**engine**) reserve enough stack for Windows AVIF uploads - (98a769a) - 0xdev
- (**engine**) avoid creating media locks for settings changes - (6a1e080) - 0xdev
- (**engine**) unlock media storage when the last owner finishes - (f4e12a1) - 0xdev
- (**engine**) require an enabled account for operator access - (4e922cd) - 0xdev
- (**engine**) release maintenance locks when their owner exits - (0befdfb) - 0xdev
- (**engine**) require an object for account access changes - (1f283ea) - 0xdev
- (**engine**) recover saved storage settings before moving files - (a006162) - 0xdev
- (**engine**) render new post titles as literal text - (ac43228) - 0xdev
- (**engine**) protect media storage during writes and removal - (730d609) - 0xdev
- (**engine**) reserve the sidebar compiler only when ready to render - (66505f6) - 0xdev
- (**engine**) pin uploads to an available storage destination - (b7eabeb) - 0xdev
- (**engine**) cap a theme's bundled stylesheet at 4 MiB - (5a98e37) - 0xdev
- (**engine**) leave theme stylesheets over 1 MiB unminified - (ee390c4) - 0xdev
- (**engine**) list media files on the blocking pool - (d0e2f24) - 0xdev
- (**engine**) declare theme layer order in linear time - (36db5c7) - 0xdev
- (**engine**) check shared sidebars on the blocking pool - (bf23a74) - 0xdev
- (**engine**) prune ended hub jobs as local ends do - (37a0a4a) - 0xdev
- (**engine**) stream media archives one file at a time - (4e94f03) - 0xdev
- (**engine**) record every sign-in and new account in the audit log - (709f8b5) - 0xdev
- (**engine**) finish a dropped media metadata edit - (91f0210) - 0xdev
- (**engine**) refuse a media move to a name without an allowed extension - (eb2f266) - 0xdev
- (**engine**) record the contributor of a dropped post-document save - (ca24d7f) - 0xdev
- (**engine**) finish a dropped Git sync with its push and audit row - (e9e0ceb) - 0xdev
- (**engine**) build after a failed write only if it may have landed - (89c8079) - 0xdev
- (**engine**) mirror a newly set Git remote inside the owned save - (fabfb47) - 0xdev
- (**engine**) request a build after a failed write when one is owed - (7a418e9) - 0xdev
- (**engine**) check a media migration in the request, not its task - (baeba26) - 0xdev
- (**engine**) arm the site build only once a write has committed - (26a2ecb) - 0xdev
- (**engine**) request no rebuild for a refused write - (099e949) - 0xdev
- (**engine**) lease media work per claim, without source recovery - (6159beb) - 0xdev
- (**engine**) finish media writes in a task the request does not own - (1c23ae2) - 0xdev
- (**engine**) request the rebuild before a write's commit is sent - (09ba59f) - 0xdev
- (**engine**) keep a post's author through trash and restore - (93febb3) - 0xdev
- (**engine**) move a restored post that has no file - (ec0958c) - 0xdev
- (**engine**) write names from sakka new as escaped TOML - (a6d9cdd) - 0xdev
- (**engine**) build the FIFO test helpers only with serve - (c4902ce) - 0xdev
- (**engine**) record media moves as media.move - (ae2888c) - 0xdev
- (**engine**) rebuild the site after media writes - (f2940cc) - 0xdev
- (**engine**) check migrate's named files and its caller - (71e481e) - 0xdev
- (**engine**) refuse a cover the page could not show - (545615e) - 0xdev
- (**engine**) put the getrusage safety comment above its unsafe block - (11a2244) - 0xdev
- (**engine**) measure uploaded media apart from image variants - (024ee22) - 0xdev
- (**engine**) drop the legacy CSS entry for home-text-body - (ab90bfc) - 0xdev
- (**engine**) cap the logged home note of a settings import - (a5041ba) - 0xdev
- (**engine**) log one warning for the home values an import drops - (f7116e3) - 0xdev
- (**engine**) tighten the home Portal preview and save checks - (6e6d37a) - 0xdev
- (**engine**) size raster frame and card image buffers to their length - (c7f9ca1) - 0xdev
- (**engine**) bound cover and icon reads for social cards - (e69f8b6) - 0xdev
- (**engine**) check the file type of WebP variants and cards from workers - (2eee13a) - 0xdev
- (**engine**) log WebP variant failures inside the worker - (77bfff9) - 0xdev
- (**engine**) drop line separators and direction overrides from worker text - (80150c9) - 0xdev
- (**engine**) grow raster frame buffers only with bytes received - (82b0397) - 0xdev
- (**engine**) crop social card covers before scaling them - (e903762) - 0xdev
- (**media**) lock accounts before the files they own - (1b1c588) - 0xdev
- (**media**) keep the current owner when a move is recorded - (a691063) - 0xdev
- (**media**) check the uploader again before publishing - (8193121) - 0xdev
- (**media**) check access before each file of an archive - (2265d00) - 0xdev
- (**media**) keep covers and icons on a file that is moved - (cfe777c) - 0xdev
- (**media**) measure free space on a fresh install - (79bbab5) - 0xdev
- (**posts**) publish a legacy scheduled post only for a current author - (6586603) - 0xdev
- (**preview**) load the theme's fonts in the preview frame - (85ca539) - 0xdev
- (**sakka**) answer 503 when a source read cannot recheck a credential - (0843fb6) - 0xdev
- (**sakka**) answer 503 when a credential cannot be checked - (06b857f) - 0xdev
- (**sakka**) answer batch media failures with their status - (2d97fbd) - 0xdev
- (**sakka**) take a waiter's ticket out of the queue however it stops - (69108d3) - 0xdev
- (**sakka**) give a freed worker permit to the oldest waiting build - (b72a3b0) - 0xdev
- (**sakka**) let builds wait for a free compiler or card worker - (0b55caa) - 0xdev
- (**sakka**) name the old address in a repairing restore's audit row - (1aaec5b) - 0xdev
- (**sakka**) write a repairing restore's audit row as the account - (6faf053) - 0xdev
- (**sakka**) report no live change after an unpublishing restore - (158c647) - 0xdev
- (**sakka**) name the space or category a new address breaks - (bff6718) - 0xdev
- (**sakka**) log what a build left out once, with matching counts - (6c2c03d) - 0xdev
- (**sakka**) record the slug repair a restore makes - (48e033d) - 0xdev
- (**sakka**) keep title-following when restore repairs a slug - (b5eaee8) - 0xdev
- (**sakka**) recover exports with the left-out keys their build used - (835177b) - 0xdev
- (**sakka**) restore a left-out post as an unpublish of its live text - (0eb9f80) - 0xdev
- (**sakka**) allow unpublishing a post the build leaves out - (1c36fa9) - 0xdev
- (**sakka**) refuse publishing posts the build leaves out - (77101c0) - 0xdev
- (**sakka**) check the space and category of every new post address - (eea497f) - 0xdev
- (**sakka**) rename a category only when its name changes - (c563f9a) - 0xdev
- (**sakka**) drop links to left-out content instead of failing builds - (069d9dd) - 0xdev
- (**sakka**) keep more than a short first word when cutting a slug - (ffd21e7) - 0xdev
- (**sakka**) start the server when a space slug breaks the rule - (84daa3d) - 0xdev
- (**sakka**) cut slugs made from long titles and names to fit - (753402c) - 0xdev
- (**sakka**) leave stored content with invalid slugs out of the build - (c04951c) - 0xdev
- (**sakka**) refuse slugs the site build rejects - (12594a9) - 0xdev
- (**sakka**) request no build from a poisoned queue on drop - (ac3adc7) - 0xdev
- (**sakka**) accept a migrated cover that kept its local copy - (dabba29) - 0xdev
- (**sakka**) queue a move's rebuild before its commit - (a9c8d5e) - 0xdev
- (**sakka**) recheck an empty migration's admin without a write lock - (e6339d0) - 0xdev
- (**sakka**) queue media rebuilds before commit and never panic in drop - (6b7110e) - 0xdev
- (**sakka**) accept readable covers stored on a remote backend - (f589230) - 0xdev
- (**sakka**) rebuild and audit committed media batches - (f717d93) - 0xdev
- (**sakka-db**) drop the old home sections setting after publish - (e3600df) - 0xdev
- (**scripts**) allow three hours for local release checks - (a585b0f) - 0xdev
- (**scripts**) run the PostgreSQL role check on Windows - (95fbb77) - 0xdev
- (**scripts**) stop the cargo-vet install when its test lists are stale - (4c599e1) - 0xdev
- (**scripts**) run cargo-vet's dump-graph tests again - (6455c80) - 0xdev
- (**scripts**) skip cargo-vet's tests that need the network - (cd6597d) - 0xdev
- (**scripts**) check every URL form of the Codeberg remote on push - (ee063fa) - 0xdev
- (**scripts**) read dep-info where Cargo 1.100 writes it - (9b6745a) - 0xdev
- (**scripts**) clean sakka's release build with cargo clean - (c0bbe97) - 0xdev
- (**serve**) run no script in a stored drawing - (de69a2b) - 0xdev
- (**serve**) give up on an OIDC provider whose discovery never answers - (6fd2897) - 0xdev
- (**settings**) refuse menu links with a script address - (cdada5a) - 0xdev
- (**themes**) clip a post by either of its class names - (6bd2a34) - 0xdev
- (**themes**) escape cover addresses inside CSS - (da94797) - 0xdev
- (**themes**) keep theme, font and module names in their folder - (cb9fb39) - 0xdev
- (**web**) update ws and glob for five security advisories - (ee9511b) - 0xdev
- (**web**) update ws and glob for five security advisories - (12daadb) - 0xdev
- (**web**) put the cursor into the name field of a new category - (94cefb4) - 0xdev
- (**web**) do not let a late category list undo a change - (6aecd4c) - 0xdev
- (**web**) ask for outdated log counts when a failed list is retried - (3164235) - 0xdev
- (**web**) save a category's new name once and not on Escape - (6cfc049) - 0xdev
- (**web**) take the category counts after a delete from the server - (feee06f) - 0xdev
- (**web**) keep the categories of a space in step with the server - (55f148a) - 0xdev
- (**web**) correct the log counts when another list is shown by then - (bf6ce6a) - 0xdev
- (**web**) update minimatch to 11.0.25 for GHSA-p9q2-3w37-w9wr - (33bcf39) - 0xdev
- (**web**) show a refused category action next to the categories - (ca9c577) - 0xdev
- (**web**) ask for log counts again after an interrupted refresh - (474b833) - 0xdev
- (**web**) update minimatch to 11.0.25 for GHSA-p9q2-3w37-w9wr - (7deb4d8) - 0xdev
- (**web**) ask for a missing log count only where its source is shown - (1ca7208) - 0xdev
- (**web**) update the log counts after unblocking an address - (0f7e805) - 0xdev
- (**web**) do not call the logs empty when a source failed - (9861e9f) - 0xdev
- (**web**) ask for a missing log count on every filter change - (0391bdf) - 0xdev
- (**web**) respect syntax-aware wiki completion in code blocks - (84087e9) - 0xdev
- (**web**) count migration errors separately from migrated files - (b7f53d9) - 0xdev
- (**web**) keep spaces on Home when a page of posts fails - (467b68a) - 0xdev
- (**web**) keep focus in the confirmation dialog after Dismiss - (fb12818) - 0xdev
- (**web**) discard an earlier S3 choice on return to Private - (80cbb96) - 0xdev
- (**web**) keep space editor writes and category refreshes current - (be63d99) - 0xdev
- (**web**) sort inheritance rows by setting key - (436d08c) - 0xdev
- (**web**) keep confirmed font changes across delayed refreshes - (e0527be) - 0xdev
- (**web**) hide the last save time while edits are pending - (4e9b317) - 0xdev
- (**web**) wait for a valid style before loading card previews - (b163f20) - 0xdev
- (**web**) refresh the encoder queue after cancel and retry - (8a510a3) - 0xdev
- (**web**) retain selection when no encoding job was accepted - (d1a070c) - 0xdev
- (**web**) show the new theme while the old request is pending - (75d38a6) - 0xdev
- (**web**) format valid dates at the limits of local time - (cc49a19) - 0xdev
- (**web**) put the make-public dialog's messages in the locale chunk - (0cee910) - 0xdev
- (**web**) open the space page for administrators without operator rights - (50e9c09) - 0xdev
- (**web**) say "No spaces yet" on Home only after loading - (118b5a8) - 0xdev
- (**web**) show, count and search every post, not the newest 100 - (eff30dd) - 0xdev
- (**web**) grey out Bold and Italic while no text is selected - (8ea4f98) - 0xdev
- (**web**) write the browser copy again after a sign-out elsewhere - (ef47906) - 0xdev
- (**web**) keep unsaved text in the browser after an old answer - (91d4196) - 0xdev
- (**web**) keep a newer draft in mind when an old save is answered - (5f42799) - 0xdev
- (**web**) save again after the browser copy could not be written - (883ea55) - 0xdev
- (**web**) offer Keep my changes only for somebody else's draft - (990be57) - 0xdev
- (**web**) let Keep my changes save after an earlier save - (48b789b) - 0xdev
- (**web**) let a save without an answer out when the draft is newer - (83b0b15) - 0xdev
- (**web**) keep an asked-for save through a conflict and a failed build - (6aaffe4) - 0xdev
- (**web**) keep an asked-for save until it has gone out - (1f60510) - 0xdev
- (**web**) keep an asked-for save through a sign-out and an action - (52d0920) - 0xdev
- (**web**) keep a wanted save through sign-in and scheduling - (289e3e7) - 0xdev
- (**web**) remember the last save the writer asked for - (5668a06) - 0xdev
- (**web**) save with the schedule the writer saw when asking - (5c7c277) - 0xdev
- (**web**) move only a schedule the writer has been told about - (a07d87a) - 0xdev
- (**web**) save a draft that another tab made public - (3aafa4b) - 0xdev
- (**web**) align the names in the wiki page tree - (0976105) - 0xdev
- (**web**) keep the move dialog open while files are moved - (4a34c9a) - 0xdev
- (**web**) hold back text when a post becomes readable earlier - (1fcb182) - 0xdev
- (**web**) update postcss-selector-parser to 7.1.8 - (4729404) - 0xdev
- (**web**) hold back text that a publish time would make public - (c922d03) - 0xdev
- (**web**) apply the styles of the wiki page tree - (b89e0cf) - 0xdev
- (**web**) show why a move was refused in the open dialog - (d7f5445) - 0xdev
- (**web**) say why an upload is refused when the name is free - (7847a01) - 0xdev
- (**web**) refuse Publish now and Schedule on a page that has changed - (230292b) - 0xdev
- (**web**) keep a post's visibility when the list cannot be read - (f95f8a2) - 0xdev
- (**web**) stop other saves after a page got more readers - (8a5974b) - 0xdev
- (**web**) show the right state and visibility after a quick edit - (9f46340) - 0xdev
- (**web**) keep automatic saves off a page that got more readers - (a130340) - 0xdev
- (**web**) announce a failed category delete's error - (5c1dee1) - 0xdev
- (**web**) make dark colour squares visible in the dark admin - (1b8f3e5) - 0xdev
- (**web**) wrap long theme names in the Assign dialog - (2a6cf9d) - 0xdev
- (**web**) tie the Name label to its field in New theme - (9e3afbe) - 0xdev
- (**web**) show no space count while it is unknown - (ea94965) - 0xdev
- (**web**) hide only the font file that was deleted - (116014f) - 0xdev
- (**web**) offer a token theme's own fonts in the editor - (b2f2208) - 0xdev
- (**web**) show a failed category delete's error in its dialog - (bd83e49) - 0xdev
- (**web**) keep the arrow out of the colour group names - (3497179) - 0xdev
- (**web**) open the New theme dialog empty - (6378574) - 0xdev
- (**web**) list light and dark values on the theme page - (ca4a7ae) - 0xdev
- (**web**) name symbols in the theme reset dialog - (132b876) - 0xdev
- (**web**) report theme page errors where they belong - (39840e1) - 0xdev
- (**web**) clear old errors and keep the focus in the theme gallery - (4c43de3) - 0xdev
- (**web**) keep a failed row's error in the Assign dialog - (3dcda3a) - 0xdev
- (**web**) take a deleted font off the list at once - (3ef0ae8) - 0xdev
- (**web**) show that the Assign dialog waits for its saves - (d7cd870) - 0xdev
- (**web**) keep old results off the theme page - (8d36c3e) - 0xdev
- (**web**) name what a theme reset deletes - (56987c7) - 0xdev
- (**web**) show a failed theme create in its dialog - (a530601) - 0xdev
- (**web**) keep the keyboard focus on the theme pages - (c5d51a4) - 0xdev
- (**web**) save quick changes in the Assign dialog in order - (7463a46) - 0xdev
- (**web**) ignore outdated reloads on the theme pages - (ba6091b) - 0xdev
- (**web**) name the text field of each theme color - (a397575) - 0xdev
- (**web**) name color group buttons without their squares - (421afef) - 0xdev
- (**web**) refresh the font list once a file is deleted - (927ac8d) - 0xdev
- (**web**) keep the theme delete dialog busy after a success - (5041e14) - 0xdev
- (**web**) keep the focus in the Duplicate name field - (d7c6d05) - 0xdev
- (**web**) keep Enter from pressing Dismiss in a form - (79358ce) - 0xdev
- (**web**) close the theme page dialogs when the theme changes - (8502276) - 0xdev
- (**web**) give the new theme dialog a valid width - (376f3e3) - 0xdev
- (**web**) open color groups from the keyboard - (c52a6b2) - 0xdev
- (**web**) show and name the font delete button - (f736a28) - 0xdev
- (**web**) count dark mode only changes on the theme page - (a89dfb2) - 0xdev
- (**web**) use the error banner in the theme confirm dialogs - (175d848) - 0xdev
- (**web**) take the preview toggle titles from the locale file - (9d5f91b) - 0xdev
- (**web**) make theme card buttons 44 px on a phone - (55301cc) - 0xdev
- (**web**) ask with the admin's dialogs in the theme pages - (4f153b7) - 0xdev
- (**web**) draw the selected Light button as a selected item - (f7a23c4) - 0xdev
- (**web**) give the Assign button a hover colour for dark mode - (c9a495c) - 0xdev
- (**web**) name the theme page's Portal link "Portal" - (0621da8) - 0xdev
- (**web**) make component cards reachable with the keyboard - (bf723dc) - 0xdev
- (**web**) show the saved colours on the theme page - (af40be7) - 0xdev
- (**web**) save theme assignments made with the keyboard - (979082d) - 0xdev
- (**web**) offer the background colour in themes with tokens - (3ba8417) - 0xdev
- (**web**) name a category delete's progress bar for screen readers - (dfbc05d) - 0xdev
- (**web**) keep a space's local storage when it is made private - (12b9991) - 0xdev
- (**web**) show why a discard was refused - (acd360a) - 0xdev
- (**web**) publish the draft that the server has after a rename - (9b036e0) - 0xdev
- (**web**) name the storage uploads go to on a space's page - (0095f98) - 0xdev
- (**web**) refuse a passed time in the Schedule dialog - (bf75324) - 0xdev
- (**web**) draw the editor error bar with the admin danger tokens - (72574c9) - 0xdev
- (**web**) save the text of a post while its rename field is empty - (e7f8f66) - 0xdev
- (**web**) do not count an open rename field as a change of the post - (f1f20b2) - 0xdev
- (**web**) keep an article shown as published while the next save fails - (9016a57) - 0xdev
- (**web**) drop the error of Publish now when the post turns out published - (0e14bdf) - 0xdev
- (**web**) show an article that is public now as published in its head - (36c8988) - 0xdev
- (**web**) keep the list of failed files inside its warning box - (a2e19aa) - 0xdev
- (**web**) say that an article is public now, whatever button was refused - (3a5dc1c) - 0xdev
- (**web**) end a rename that was refused, and send only a confirmed slug - (ee35aad) - 0xdev
- (**web**) ask for a refused new address again with the next press - (dd234c2) - 0xdev
- (**web**) keep the time of a draft on every save of a note or wiki page - (6c16623) - 0xdev
- (**web**) keep the local copy when a post is not found after a lost answer - (5cb4d26) - 0xdev
- (**web**) keep the reason of a refused press past automatic saves - (eb754e8) - 0xdev
- (**web**) say on every tab why a save failed, and name the next one - (410c460) - 0xdev
- (**web**) name the pressed action when the post changed meanwhile - (cabccac) - 0xdev
- (**web**) ask again before saving to more readers than the editor knew - (bf9b737) - 0xdev
- (**web**) compare publish times as points in time - (8cdbc3d) - 0xdev
- (**web**) keep text of a blocked article off a page published meanwhile - (3238a90) - 0xdev
- (**web**) let the server decide whether a save still fits the post - (e6bd988) - 0xdev
- (**web**) show the time of a blocked article in its schedule dialog - (b228c17) - 0xdev
- (**web**) grey out disabled buttons of a post selection - (cf30af7) - 0xdev
- (**web**) show a clean add-on scan in the success colour - (ddcab4b) - 0xdev
- (**web**) end the Scheduled label in the editor at the publish time - (fcbde7b) - 0xdev
- (**web**) read the post again after a save without an answer - (739f7fe) - 0xdev
- (**web**) send the draft state with a new publish time - (d394797) - 0xdev
- (**web**) show the state a post has after a save - (f7647b2) - 0xdev
- (**web**) draw Published in the page editor without a dot - (e6cd2c6) - 0xdev
- (**web**) send visibility, draft state and time only when changed - (d3adbf8) - 0xdev
- (**web**) say that at least so many files were uploaded - (4b6b5ac) - 0xdev
- (**web**) keep a space private when an older page saves it - (1acf873) - 0xdev
- (**web**) select no file when only part of an upload succeeded - (105fde4) - 0xdev
- (**web**) use the files stored before an upload failed - (b1c8074) - 0xdev
- (**web**) save only the space settings that were changed - (38e9162) - 0xdev
- (**web**) read the status only once a publish has finished - (12af4cc) - 0xdev
- (**web**) show the file list when a storage move moved nothing - (3e58128) - 0xdev
- (**web**) warn when a private space stores its files on S3 - (1bf8dea) - 0xdev
- (**web**) clear a space's optional settings when they are emptied - (f1c0c6d) - 0xdev
- (**web**) say why the server refused a quick edit - (ca16457) - 0xdev
- (**web**) offer no bulk move or trash for a post changed only in part - (a8f8c2c) - 0xdev
- (**web**) keep an article blocked when an administrator empties its time - (9eda0e5) - 0xdev
- (**web**) end the blocked label once a post has a new time - (7da8263) - 0xdev
- (**web**) keep a later schedule and an unseen save error - (3f19178) - 0xdev
- (**web**) let a page be left after its save was refused for good - (28fd50b) - 0xdev
- (**web**) keep a public page public when a copy has a later time - (e346a06) - 0xdev
- (**web**) save a removed publish time before the page is left - (045924f) - 0xdev
- (**web**) keep a page's draft state when a local copy is opened - (8e20bd7) - 0xdev
- (**web**) keep Schedule blocked while the time field is empty - (3c88f6f) - 0xdev
- (**web**) treat an unreadable publish time as not public yet - (8ae1e1e) - 0xdev
- (**web**) make a scheduled page a draft when its time is removed - (5d6be1e) - 0xdev
- (**web**) keep the editor open while a blocked post is published - (4a6a3c0) - 0xdev
- (**web**) take only what may be changed from the copy in the browser - (8c21574) - 0xdev
- (**web**) do not offer to move or trash a post changed only in part - (f03dcbe) - 0xdev
- (**web**) keep the blocked time when an administrator saves a draft - (a0ee82c) - 0xdev
- (**web**) offer every field again after a quick edit ends a block - (8ba387c) - 0xdev
- (**web**) keep the editor open to its author while a block ends - (bdbca06) - 0xdev
- (**web**) disable what an administrator may not change in a post - (a8704ff) - 0xdev
- (**web**) read the time field again when it is left - (36d7e1d) - 0xdev
- (**web**) keep the schedule time while its year is typed - (920c087) - 0xdev
- (**web**) let the editor take input again after a failed route change - (139463d) - 0xdev
- (**web**) keep a blocked draft for a time that is over - (959a5b3) - 0xdev
- (**web**) take no input while a save ends the block of a post - (1cb63ed) - 0xdev
- (**web**) do not recreate a missing note that was loaded before - (3024783) - 0xdev
- (**web**) update the row of a post whose block a quick edit ended - (e86c263) - 0xdev
- (**web**) keep the publication time while a new one is incomplete - (d4c6999) - 0xdev
- (**web**) schedule a blocked note that the server made a draft - (8e09fde) - 0xdev
- (**web**) autosave a note only with a complete publication time - (cd75b7f) - 0xdev
- (**web**) close a blocked post when its new time hides it from the user - (2dbb85a) - 0xdev
- (**web**) say that a note is not found instead of opening an empty one - (c051e81) - 0xdev
- (**web**) load the messages of a status pill only once - (0233c59) - 0xdev
- (**web**) show a blocked schedule in the list of notes - (a282622) - 0xdev
- (**web**) show the dashboard when only the blocked count fails - (b1b71a4) - 0xdev
- (**web**) count blocked posts out of the blocked list - (6b3aa63) - 0xdev
- (**web**) show the new state of a post after a quick edit - (3bfc4fa) - 0xdev
- (**web**) retry pictures that fail soon after a media list reading - (b8c2573) - 0xdev
- (**web**) store uploads from space and page settings in the space - (81478a3) - 0xdev
- (**web**) keep the folder of a space's cover and cover video - (0863de9) - 0xdev
- (**web**) store the name of a picked media file, not its address - (37ae3af) - 0xdev
- (**web**) keep the media addresses of an editor preview - (93b7d11) - 0xdev
- (**web**) say that an upload took too long instead of HTTP 504 - (c70b505) - 0xdev
- (**web**) keep the preview when the retry for its page fails - (798dcbf) - 0xdev
- (**web**) stop waiting for a preview that never answers - (999b7af) - 0xdev
- (**web**) mark S3 storages in the space editor's storage picker - (8a43847) - 0xdev
- (**web**) store files added in the post editor in the post's space - (49fda87) - 0xdev
- (**web**) use a picked storage for one upload only - (9f6b1b5) - 0xdev
- (**web**) keep the try again text when no server answered - (864798a) - 0xdev
- (**web**) drop a wrong warning from the storage removal dialog - (4bf9bc4) - 0xdev
- (**web**) show why an account access change was refused - (7dcfdf4) - 0xdev
- (**web**) translate the question asked before deleting a post - (cfc5555) - 0xdev
- (**web**) let a note be deleted while it is being autosaved - (badc2cb) - 0xdev
- (**web**) say why a post cannot be renamed while the form is incomplete - (48df767) - 0xdev
- (**web**) ask again for a post page the server had no slot for - (0e75bd7) - 0xdev
- (**web**) keep one preview request in flight per page editor - (90ddb93) - 0xdev
- (**web**) update postcss-selector-parser to 7.1.8 - (5b0d664) - 0xdev
- (**web**) reopen images outside the newest 500 media files - (15a2b85) - 0xdev
- (**web**) confirm moving a note to Trash only once - (3eff3dd) - 0xdev
- (**web**) connect inline note actions on both sides of the editor - (1397ac4) - 0xdev
- (**web**) save a note's new slug from the Note info prompt - (916c0b5) - 0xdev
- (**web**) wrap long account names in confirmation dialogs - (5a9da0f) - 0xdev
- (**web**) keep Trash retries limited to unfinished posts - (770ebae) - 0xdev
- (**web**) show known Trash counts and clarify who can restore posts - (e486daa) - 0xdev
- (**web**) keep default uploads available without storage settings - (63d32ab) - 0xdev
- (**web**) expand dialogs around open search results - (2c43a32) - 0xdev
- (**web**) give section editor fields 44px phone targets - (8e207e0) - 0xdev
- (**web**) prevent Add from overwriting an existing media backend - (599b933) - 0xdev
- (**web**) give gallery alt text and its checkbox 44px targets on a phone - (bb3f3c2) - 0xdev
- (**web**) give the focal point buttons 44px touch targets on a phone - (edb15e6) - 0xdev
- (**web**) offer only tags of the same kind as merge targets - (c675469) - 0xdev
- (**web**) put every merged locale file in the locale chunk - (40a3d15) - 0xdev
- (**web**) type the confirmation text helper by the calls it makes - (cf886f2) - 0xdev
- (**web**) give the tag list count a singular form - (4cb5498) - 0xdev
- (**web**) mark deleted accounts in the audit log - (f116d35) - 0xdev
- (**web**) close the date filter when Enter chooses a preset - (04e3a19) - 0xdev
- (**web**) update vite to 7.3.8 for GHSA-p4f5-76q4-ffq7 - (e10951c) - 0xdev
- (**web**) align sortable DataTable header labels to the left - (1f653df) - 0xdev
- (**web**) ask again for the signed-in user after a server error - (9689dc4) - 0xdev
- (**web**) name the Git authentication and migration pickers - (55cf9e9) - 0xdev
- (**web**) reload the media list when a batch request fails - (b7b3962) - 0xdev
- (**web**) read the managed editor fixtures' WASM from its build - (21893ee) - 0xdev
- (**web**) set sortable DataTable headers in the header font - (b6c1e73) - 0xdev
- (**web**) draw the DataTable header and row lines - (9cce767) - 0xdev
- (**web**) read the post file test worker's WASM from its build - (754cfce) - 0xdev
- (**web**) name the media Type picker by its label - (7c41d69) - 0xdev
- (**web**) read the editor WASM builds the variables name under vitest - (719e9af) - 0xdev
- (**web**) update semver to 7.8.6 for GHSA-rfgr-cjwv-66j6 - (bc49d3a) - 0xdev
- (**web**) let a selected media card show its accent tint - (f72a84c) - 0xdev
- (**web**) let the active media space show its accent tint - (bf94868) - 0xdev
- (**web**) let the active history entry show its accent tint - (8635b44) - 0xdev
- (**web**) let the media visibility toggle show its state fill - (c861593) - 0xdev
- (**web**) fill unselected tag filter rows with the accent tint on hover - (c75ef49) - 0xdev
- (**web**) outline tinted controls in their text colour on hover - (4abd236) - 0xdev
- (**web**) draw the address rename input on the warning tint - (3d2d166) - 0xdev
- (**web**) draw the Paired card style label as the amber Badge - (f9bdfba) - 0xdev
- (**web**) draw the bundle star tile on the warning tint - (0f57b2f) - 0xdev
- (**web**) draw the homepage scope tile in Badge's teal colours - (7a8d7da) - 0xdev
- (**web**) draw a selected media backend like the selected All button - (9175781) - 0xdev
- (**web**) give remove buttons on hovered rows a danger-tint hover - (0b45189) - 0xdev
- (**web**) draw the users card Delete button on the danger tint - (6af8d58) - 0xdev
- (**web**) draw a frozen bundle's toggle on the warning tint - (4a62356) - 0xdev
- (**web**) draw a private file's visibility toggle on the warning tint - (597b2ea) - 0xdev
- (**web**) draw the active Light button on the warning tint - (2514cd5) - 0xdev
- (**web**) draw the theme component override count as a Badge - (ab6e82b) - 0xdev
- (**web**) collapse DataTable borders so a click anywhere opens a row - (1f2aa18) - 0xdev
- (**web**) draw the component inheritance chips as Badges - (1d5aca0) - 0xdev
- (**web**) draw the decoration placement chips as Badges - (8f75f36) - 0xdev
- (**web**) draw the delete category draft chip as the draft Badge - (3bd449e) - 0xdev
- (**web**) draw the media card chips as Badges - (30e00d2) - 0xdev
- (**web**) draw the snippet type chip as a Badge - (3791ba6) - 0xdev
- (**web**) draw the history panel change types as Badges - (f67af4a) - 0xdev
- (**web**) draw the command palette kind chips as Badges - (d752d00) - 0xdev
- (**web**) add a teal Badge variant - (98bb67b) - 0xdev
- (**web**) draw the tag filter's included and excluded tags on the tints - (0df1715) - 0xdev
- (**web**) draw filter pills in the admin fills and text colours - (8c368b6) - 0xdev
- (**web**) draw danger hovers on the danger tint - (fb14c9b) - 0xdev
- (**web**) draw success notices on the success tint - (25fb179) - 0xdev
- (**web**) draw warning notices on the warning tint - (4b2e5a5) - 0xdev
- (**web**) draw error notices on the danger tint - (e24a33b) - 0xdev
- (**web**) add status tints for notices and danger hovers - (2487e85) - 0xdev
- (**web**) draw draft space pages with the Draft badge - (2a29255) - 0xdev
- (**web**) draw grey and placeholder text in the admin text colours - (6410350) - 0xdev
- (**web**) draw the cover and spoiler image remove links in danger text - (fed0db0) - 0xdev
- (**web**) draw amber text and icons in the warning text colour - (42373c7) - 0xdev
- (**web**) draw green success text in the success text colour - (2e7b984) - 0xdev
- (**web**) draw red error text on the surface in the danger text colour - (aa543ba) - 0xdev
- (**web**) draw published space pages with the Published badge - (0ec5ff2) - 0xdev
- (**web**) draw text on the accent tint in the accent text colour - (5b87b56) - 0xdev
- (**web**) mix badge and tag chip fills into the surface colour - (a7a91d0) - 0xdev
- (**web**) use the shared badge for theme chips and add-on scan results - (8efe35d) - 0xdev
- (**web**) darken named colour badge text to keep contrast - (6e27448) - 0xdev
- (**web**) draw the Private badge on a tint of the text colour - (b681f9c) - 0xdev
- (**web**) lighten dark muted text to keep 4.5:1 on the accent tint - (e6f5dff) - 0xdev
- (**web**) add an accent text colour for Scheduled and accent labels - (c6b67cc) - 0xdev
- (**web**) darken success and warning text to keep contrast on badges - (9e46b9a) - 0xdev
- (**web**) add a danger text colour and use it for red text - (c85105f) - 0xdev
- (**web**) draw success and warning text in their text colours - (02a8d27) - 0xdev
- (**web**) draw Published in the Posts table with the shared badges - (87ee441) - 0xdev
- (**web**) draw status badge text with contrast-checked colour tokens - (006912b) - 0xdev
- (**web**) write media.move audit rows as "Moved {item}" - (99a91c4) - 0xdev
- (**web**) draw every empty list with the shared empty state - (1108cb4) - 0xdev
- (**web**) write audit log rows as sentences - (da60a1e) - 0xdev
- (**web**) say why editor buttons are disabled - (6e7f91b) - 0xdev
- (**web**) show the value that applies in unset settings - (176a6e7) - 0xdev
- (**web**) draw every post status with the shared badge - (df70ae1) - 0xdev
- (**web**) name the firewall switch in its status panel - (e5757a1) - 0xdev
- (**web**) use the page width on Home and the Library modules tab - (d10ca80) - 0xdev
- (**web**) drop repeated component names and test-site sample text - (a1998cd) - 0xdev
- (**web**) make phone tap targets at least 44 px - (2afa8bf) - 0xdev
- (**web**) open the phone menu with the current view on screen - (e185707) - 0xdev
- (**web**) show a tab's focus ring at once instead of animating it - (4d4d7a0) - 0xdev
- (**web**) say some changes are live after a partly failed theme publish - (d2d6313) - 0xdev
- (**web**) keep the Invitations table and side panel at 1280 px - (7cdc573) - 0xdev
- (**web**) line Invitations and Members up with the page title - (40a919e) - 0xdev
- (**web**) let a stacked settings form row shrink to a phone - (179c9f4) - 0xdev
- (**web**) count generated image variants with Build on the Dashboard - (69aefc9) - 0xdev
- (**web**) read Unpublished changes for a draft ahead of the live page - (00c601c) - 0xdev
- (**web**) open space Settings and Customize with the page header - (f89be8b) - 0xdev
- (**web**) show the data sources line on the Firewall Automated tab - (6302a96) - 0xdev
- (**web**) fill destructive buttons with the admin danger colour - (d45d04b) - 0xdev
- (**web**) give every settings page the 768 px card width - (9fc544b) - 0xdev
- (**web**) draw Add rule as the primary button - (3710c71) - 0xdev
- (**web**) update vue-i18n and intlify packages to 11.4.24 - (2a76a4e) - 0xdev
- (**web**) type a settings import file as the engine reads it - (c4c6f5c) - 0xdev
- (**web**) give the location filter and the space rail one name order - (a0868be) - 0xdev
- (**web**) name the add-ons scope select - (aa55caf) - 0xdev
- (**web**) read a bare date as a calendar day in relative times - (a86db89) - 0xdev
- (**web**) sort location filter names like the space rail - (682f430) - 0xdev
- (**web**) show no page count before the pages list loads - (a052a15) - 0xdev
- (**web**) open a legacy page whose stored body is not a list - (8b7017a) - 0xdev
- (**web**) make the space name a link in the spaces list - (ec318dc) - 0xdev
- (**web**) take the settings export type from the engine contract - (8a1360c) - 0xdev
- (**web**) hide member actions when the signed-in user is unknown - (f8644f5) - 0xdev
- (**web**) show date and time in the log feed - (b8bd090) - 0xdev
- (**web**) keep the admin entry chunk under the build size limit - (1b95e80) - 0xdev
- (**web**) show and keep an unset spaces count in the section editor - (9f53a7b) - 0xdev
- (**web**) keep the Add member dialog usable on phones and the count honest - (a0535e9) - 0xdev
- (**web**) leave yourself out of draft-share suggestions - (518ab3c) - 0xdev
- (**web**) count yourself in Members and use the shared role select - (ac9fb25) - 0xdev
- (**web**) keep Publish off when a block page fails to parse - (f74dbf3) - 0xdev
- (**web**) let a failed publish be retried and keep publish states honest - (28d2554) - 0xdev
- (**web**) name the save action Publish where it goes live - (b8007e4) - 0xdev
- (**web**) remove explanation text from Firewall, Encoding and Profile - (9663c2a) - 0xdev
- (**web**) pick white or black Sign in text by contrast with the accent - (1f36da3) - 0xdev
- (**web**) use the さ mark on the editor rails and sign-in pages - (bdea6f4) - 0xdev
- (**web**) show the side navigation on the Layout screen - (597725b) - 0xdev
- (**web**) close the phone menu on resize and keep the phone title on one line - (e565dc4) - 0xdev
- (**web**) keep rail tiles in place and highlight one rail item - (5108f9f) - 0xdev
- (**web**) drop the typed plus from the table editor buttons - (abd77b9) - 0xdev
- (**web**) give account settings the page header and drop typed plus signs - (0bd645e) - 0xdev
- (**web**) start every admin screen with the shared page header - (72c6b83) - 0xdev
- (**web**) let the page header wrap and expose its count - (a6d86ea) - 0xdev
- (**web**) keep the table page in range when rows are removed - (e1c26d9) - 0xdev
- (**web**) use the shared select for the Trash space filter - (a1c09c5) - 0xdev
- (**web**) confirm invitation revokes and keep create and edit errors apart - (ba9a1f5) - 0xdev
- (**web**) rebuild the Invitations screen on the shared parts - (57411d0) - 0xdev
- (**web**) label Restore and move permanent delete into the Trash row menu - (8c937d3) - 0xdev
- (**web**) name the instance default media backend in the space editor - (873c5de) - 0xdev
- (**web**) put the role limit in the control column and test failed writes - (bb7371f) - 0xdev
- (**web**) show space permission status in the row descriptions - (ab83a21) - 0xdev
- (**web**) show the override role as a badge and align the add row - (a297ee7) - 0xdev
- (**web**) add security overrides from one settings row - (1b12eb3) - 0xdev
- (**web**) name the instance default media backend - (c3b1db7) - 0xdev
- (**web**) name the default license in quick edit and post settings - (56d468f) - 0xdev
- (**web**) name the instance default and its value - (c99b0d1) - 0xdev
- (**web**) drop the last disabled fades and the hover on disabled selects - (399be48) - 0xdev
- (**web**) keep disabled selects and inputs readable in dark mode - (13c8a7d) - 0xdev
- (**web**) show date and time in logs, encoding and the table view - (35bca74) - 0xdev
- (**web**) show nothing for a missing admin date instead of failing - (d24f3ea) - 0xdev
- (**web**) show admin dates in the UI language - (f30b6a5) - 0xdev
- (**web**) keep the OptionSelect highlight on the chosen value while closed - (7a6d1ca) - 0xdev
- (**web**) keep a chosen OptionSelect value when Tab leaves the list - (39375dc) - 0xdev
- (**web**) reach Firewall tabs by arrow key in the focus-ring check - (d45aded) - 0xdev
- (**web**) let the parent own TabBar selection and keep Firewall tab links - (92dbc0e) - 0xdev
- (**web**) keep package.json values on one line in the notices - (af31143) - 0xdev
- (**web**) list the icon sets and package sources in the licence notices - (7c12683) - 0xdev
- (**web**) tighten licence file names and keep cached worker packages - (ddd7ee9) - 0xdev
- (**web**) poll for changes every second in the dev container - (b5947c9) - 0xdev
- (**web**) ship NOTICE files and every licence file in the notices file - (80b0f19) - 0xdev
- (**web**) take licence package roots from the path and cover worker builds - (c890b06) - 0xdev
- (**web**) stop stale upload requests and a stale allowance message - (1ad072a) - 0xdev
- (**web**) refuse a default allowance below 1 MB in Settings > Media - (785397e) - 0xdev
- (**web**) give the role select its own line on the Users phone card - (4698aba) - 0xdev
- (**web**) show refused drops in the code editor - (d9f6b4c) - 0xdev
- (**web**) round the used upload figure down in "X of Y" - (b0504a8) - 0xdev
- (**web**) end /write upload refusals with one full stop - (e78e876) - 0xdev
- (**web**) keep the newest upload usage figure - (18c2e67) - 0xdev
- (**web**) state the real upload percent past the site cap - (8d5e25b) - 0xdev
- (**web**) show the upload cap only in the md storage widget - (52b76e1) - 0xdev
- (**web**) place allowance save errors by the chosen option - (6c82a53) - 0xdev
- (**web**) name the allowance dialog's radio group - (07dccca) - 0xdev
- (**web**) wrap long dialog titles in BaseModal - (8f6e64f) - 0xdev
- (**web**) show the load error on a failed Media settings load - (e606676) - 0xdev
- (**web**) load Media settings when upload usage fails - (e31d832) - 0xdev
- (**web**) offer Undo on the upload limit rows - (dc8f020) - 0xdev
- (**web**) mark size text that is not a size invalid - (86b9038) - 0xdev
- (**web**) name the unit select in the byte size input - (dc9945a) - 0xdev
- (**web**) reload the media list after a refused upload batch - (8c5ece8) - 0xdev
- (**web**) keep the MIT notice of the ported WebAuthn helpers - (45e1120) - 0xdev
- (**web**) let the fetch allowlist test pass the type check - (02fc94f) - 0xdev
- (**web**) keep the allowance dialog open while it saves - (9c534c2) - 0xdev
- (**web**) wire the meta rail's slug, licence and delete actions in every editor layout - (b41540d) - 0xdev
- (**web**) name the command palette and media preview dialogs - (72f55c3) - 0xdev
- (**web**) disable colour swatches on a read-only theme - (c7920df) - 0xdev
- (**web**) show LSP hover docs formatted again - (5df97d1) - 0xdev
- (**web**) open shared popovers from their pressed button - (1480e41) - 0xdev
- (**web**) keep Escape on the colour swatch from the row around it - (166ae46) - 0xdev
- (**web**) keep the New post modal open on Escape in its category field - (5642c88) - 0xdev
- (**web**) let editor keys through EditorDialog, quiet shortcuts behind it - (06f3dc6) - 0xdev
- (**web**) gate modal dismissal on the current prop, keep editor keys in - (b64f250) - 0xdev
- (**web**) centre modal dialogs and expect native Tab handling - (4771d01) - 0xdev
- (**web**) keep modals at the end of body and in step with the browser - (7c18d34) - 0xdev
- stop a category delete when its account is disabled - (3e9607e) - 0xdev
- refuse addresses the site build cannot write - (dfd65fd) - 0xdev
- stop invitations bound to a provider identity - (f9742f4) - 0xdev
- end the share links of an account that loses access - (98970e4) - 0xdev
- reject malformed workflows and duplicate required steps - (89037ee) - 0xdev
- run overlapping binary tests in their first matching group - (71dd182) - 0xdev
- start on a copied site folder - (04ba076) - 0xdev
- keep the text of a schedule that the writer has not seen - (47fab87) - 0xdev
- say why an OIDC sign-in needs two-factor authentication - (b9c166f) - 0xdev
- upload to the storage chosen on the space's page - (f5bf826) - 0xdev
- check the size of a file before it is uploaded - (265f3c7) - 0xdev
- answer a stalled upload with 400 instead of 408 - (5aa49a0) - 0xdev
- update the upload default on the media config route - (2d995a5) - 0xdev
- name the tags in refusals and keep Ribotag text out of answers - (06a3267) - 0xdev
- name merge and implication refusals without internal ids - (96369d5) - 0xdev
- name deleted accounts by username and id in the audit log - (e7a03d1) - 0xdev
- keep the username on audit rows of deleted accounts - (1f1efee) - 0xdev
- record media migrations as media.migrate - (a075bc9) - 0xdev
- move media visibility to its own /media-visibility route - (3955770) - 0xdev
- export documents that link to left-out content - (4d8b2ff) - 0xdev
- audit the older route's trashing of file-backed posts - (9b242b1) - 0xdev
- check the database in GET /api/health - (c481a92) - 0xdev
- audit post moves and post document deletes - (56f7e4c) - 0xdev
- audit post document restores and draft discards - (6f33f95) - 0xdev
- audit post document schedules - (a1df3ce) - 0xdev
- audit post document creates, imports and first saves - (23e619b) - 0xdev
- audit post document saves, publishes and unpublishes - (358acd3) - 0xdev
- preserve recovery errors and trim duplicate media checks - (f48242b) - 0xdev
- unify media resolution and cover authorization - (4bbd714) - 0xdev
- draw social card text at 4.5:1 contrast or better - (a6885e8) - 0xdev
- refuse S3 backends missing a setting they need - (65d323c) - 0xdev
- hide a post whose publish time is not a time - (50d0379) - 0xdev
- wait for a rootless dev server container in one WSL call - (f9a2db0) - 0xdev
- ship highlight.js's licence beside the vendored bundle - (117df7b) - 0xdev
- tell a dev server kill from a stop and refuse an unproxied port - (1fb919b) - 0xdev
- keep shutdown steps out of reach of a further Ctrl+C - (763eeaa) - 0xdev
- tie pasta to its own start and pass on Vite's exit code - (a615137) - 0xdev
- stop the dev server cleanly and name the checkout holding its port - (a7ab8df) - 0xdev
- leave podman errors out of the just web lock hint - (ee9a070) - 0xdev
- send the latest signal to pnpm and trap before the prologue - (7742b16) - 0xdev
- suggest just web lock only after pnpm itself failed the install - (8f46721) - 0xdev
- label lint-fix's list of untracked files as untracked - (e9fff39) - 0xdev
- compare local packages only when web/package.json names some - (1129e9b) - 0xdev
- pass on INT and TERM that arrive before pnpm handles them - (269ddd8) - 0xdev
- narrow web container rights and clarify just web output - (a6d0ec7) - 0xdev
- let Ctrl+C stop web installs and dependency changes - (20bdc86) - 0xdev
- treat edits to local file: packages as a stale web install - (51f34fd) - 0xdev
- show what the deps scratch copy refused and how to recover - (1c9f442) - 0xdev
- check the scratch copy before writing back web/ package files - (4acc052) - 0xdev
- mount the corepack volume read-only in offline web kinds - (eca9eff) - 0xdev
- let web kinds that write the checkout set file modes - (4c37e72) - 0xdev
- run dependency changes in a scratch copy of web/ - (4ad6eb4) - 0xdev
- put a pnpm command on PATH in the web container - (4a4f751) - 0xdev
- tighten the Playwright image and env path checks - (d5c26b6) - 0xdev
- write managed-post draft audit rows in their transactions - (7c6779d) - 0xdev
- write the honeypot audit row with the hit - (9f4944e) - 0xdev
- write post audit rows in the post's transaction - (69edb3e) - 0xdev
- write media audit rows with their metadata change - (d59b1ed) - 0xdev
- write the space invitation audit row with the invitation - (a1e4f40) - 0xdev
- write settings audit rows in the settings transaction - (5f2ae6c) - 0xdev
- write space policy audit rows in the policy's transaction - (b7e7b38) - 0xdev
- write user role and delete audit rows in their transaction - (be3142b) - 0xdev
- write theme audit rows with their change - (df8a6a6) - 0xdev
- write lib audit rows in the lib write's transaction - (48d29a0) - 0xdev
- write git audit rows with their change - (6a3ccdc) - 0xdev
- write space audit rows in the space's transaction - (71af4a8) - 0xdev
- write category audit rows in the category's transaction - (27a87b9) - 0xdev
- write second-factor audit rows in their write's transaction - (b95700c) - 0xdev
- write sign-in and registration audit rows with their change - (83a5b9d) - 0xdev
- keep the scripts importable on Python 3.11 - (d70201b) - 0xdev
- match podman volume errors anywhere in stderr - (fdad924) - 0xdev
- tighten just web output and forget-windows checks - (aa77bf3) - 0xdev
- keep the forget-windows code and tests portable - (50f1080) - 0xdev
- name named pipes when the web output check fails - (27f5f55) - 0xdev
- run the web link checks in tests and report pipes - (29eb5fe) - 0xdev
- name the linked path and reject links left in web outputs - (20d3ef5) - 0xdev
- refuse symlinked outputs and tighten web container setup - (7c88c88) - 0xdev
- trust the checkout path when reading the local CI config - (1857326) - 0xdev
- point the local CI config docs and route test at the common git dir - (c822c8e) - 0xdev
- check a job's source after its credential in admission - (98a5f6a) - 0xdev
- stamp the job source revision inside job admission - (3d9aef4) - 0xdev
- recheck the credential in account self-service writes - (7ca39e8) - 0xdev
- write the password change audit row in its transaction - (73db548) - 0xdev
- apply the network zone to optional sign-in on public routes - (f0ff7a7) - 0xdev
- find the compiler probe from Cargo's build messages - (a3d80aa) - 0xdev
#### Performance Improvements
- (**api**) look up a category's files off the runtime thread - (fc0493d) - 0xdev
- (**db**) build the log indexes before dropping the old ones - (f527a74) - 0xdev
- (**db**) seek to the SQLite encoding log cursor - (db80779) - 0xdev
- (**db**) index the log tables in their page order - (d7b6e09) - 0xdev
- (**db**) count tagged files per space from a generated column - (e295894) - 0xdev
- (**engine**) count encoding jobs without reading their error logs - (3c97bc6) - 0xdev
- (**engine**) look up administrators only for blocked posts - (f406ebd) - 0xdev
- (**engine**) warm PostgreSQL pools before cancellation tests - (7ac60eb) - 0xdev
- (**engine**) add in-process WebP and card baselines to the raster bench - (dd73657) - 0xdev
- (**engine**) set raster worker limits from measurements - (a2659a6) - 0xdev
- (**engine**) restore and snapshot PostgreSQL worlds on fixture pools - (12f2956) - 0xdev
- (**engine**) list a world's tables once per fixture - (d591fb5) - 0xdev
- (**engine**) hash the test API token and password once per process - (ad801bc) - 0xdev
- (**engine**) dump a SQLite world in two queries per database - (6bacb17) - 0xdev
- (**sakka**) canonicalize the media folder once per card build - (223fab7) - 0xdev
- (**web**) keep one date formatter per language - (1d6e069) - 0xdev
- (**web**) load theme validators with their pages - (c00af8c) - 0xdev
- drop the podman volume exists call before each web run - (3ae6373) - 0xdev
#### Revert
- fix(engine): publish from the list no wider than the list shows - (bb2aacb) - 0xdev
- fix(engine): tell a save that somebody else saved the record meanwhile - (a1609ff) - 0xdev
#### Documentation
- (**backend**) put the origin_from note on origin_from - (fa15d3f) - 0xdev
- (**db**) correct the lock order of the upload limit - (50b2c2a) - 0xdev
- (**engine**) tell when text is stored despite another draft state - (cef22f4) - 0xdev
- (**engine**) correct two comments on upload limits - (20eabb1) - 0xdev
- (**engine**) say what owned work holds until it ends - (463aa25) - 0xdev
- (**engine**) say share links default to 24 hours - (872338e) - 0xdev
- (**engine**) correct raster worker comments and test names - (5696c49) - 0xdev
- (**web**) say what a more visible post is - (7c7cd9f) - 0xdev
- (**web**) describe the FormField row column as up to 320px wide - (bada97f) - 0xdev
- (**web**) drop the live line comment's reference to a removed helper - (93ca4a0) - 0xdev
- say how to end the share links of a post - (97170b1) - 0xdev
- add upgrade notes for share links, invitations and themes - (2d67002) - 0xdev
- add the video tools on Windows and macOS to the upgrade notes - (17f4448) - 0xdev
- say what to do with older covers of private spaces - (12102f7) - 0xdev
- add account and schedule changes to the upgrade notes - (66fbad4) - 0xdev
- say where trusted_proxies goes and when it applies - (ebd1b72) - 0xdev
- explain how to run Sakka behind a reverse proxy - (25c5548) - 0xdev
- clarify restore targets and storage removal prerequisites - (2621167) - 0xdev
- explain how to back up and restore a Sakka site - (d6e0f3c) - 0xdev
- say every push of main needs a passed local release check - (08d15aa) - 0xdev
- correct the home Portal theme and downgrade notes - (b85d203) - 0xdev
- say the home sections keep the section-wrap class - (4152199) - 0xdev
- add upgrade notes for the home Portal - (f8b9b4f) - 0xdev
- list the image worker limits in the README - (a6d52c6) - 0xdev
- say site builds fail without the worker - (6862f55) - 0xdev
- state the Linux 6.12 requirement for image uploads - (d83d554) - 0xdev
- say what logout and encoding submit check now - (4e5be5c) - 0xdev
#### Tests
- (**api**) keep the time limit of a delete batch in the sign-in test - (0fda3c4) - 0xdev
- (**api**) expect the deletion count to refuse the files of the name walk - (2afb66e) - 0xdev
- (**api**) require both outcomes in the account deletion races - (ee89e96) - 0xdev
- (**api**) cover share links made with the instance token - (5bcdae8) - 0xdev
- (**api**) meet an account deletion at every step of a request - (0f807af) - 0xdev
- (**api**) expect Windows to refuse a stored category named con - (fb97a0d) - 0xdev
- (**api**) tighten the origin-check and GET-walk tests - (83f3423) - 0xdev
- (**api**) send every GET from a sibling origin and fail on writes - (8f9b2e9) - 0xdev
- (**api**) send session writes to every route from other origins - (c71d9ac) - 0xdev
- (**api**) keep the cancelled capture test's deadline below the cap - (8cd2d0b) - 0xdev
- (**api**) keep investigation test deadlines below the one-hour cap - (ae9c9fa) - 0xdev
- (**api**) release a held write once the revocation waits on its lock - (1a6225a) - 0xdev
- (**api**) scan reader_routes in the top-level router allowlist - (e606b58) - 0xdev
- (**api**) seed the spaces and sources the shared gate checks - (63e1aa4) - 0xdev
- (**api**) attack the remaining public output transitions - (ca9b022) - 0xdev
- (**api**) classify route parameters and walk hidden spaces - (ba58ab7) - 0xdev
- (**api**) give tests an API router that records an origin - (8e7feb6) - 0xdev
- (**api**) require a fixture or exemption for every mutating route - (3f8eda7) - 0xdev
- (**api**) record the private-space verdicts of the admin fixtures - (d9a6df2) - 0xdev
- (**api**) prove sidebar, page, navigation and portal previews write nothing - (2777c4f) - 0xdev
- (**api**) remove a kept admin's space role only in private spaces - (d8bd619) - 0xdev
- (**api**) attack writes by admins who keep one of two roles - (c79f311) - 0xdev
- (**api**) present the instance token from localhost in the CSRF test - (eccc895) - 0xdev
- (**api**) run the writer fixtures now that account delete works - (7b4e1db) - 0xdev
- (**api**) attack capabilities of jobs a remote hub runs - (141fb28) - 0xdev
- (**api**) attack localhost credentials from the LAN and on public routes - (6c23d53) - 0xdev
- (**api**) attack credentials used outside the zone that minted them - (33d2bc7) - 0xdev
- (**api**) run the protected route fixtures through the new harness - (d05b3f4) - 0xdev
- (**api**) find the passkey MFA branch by its admission refusal - (2f390f9) - 0xdev
- (**api**) walk read routes for private data - (a85f72c) - 0xdev
- (**api**) add write fixtures for space pages, shares and previews - (30df907) - 0xdev
- (**api**) add write fixtures for self-service, theme and site routes - (d77b078) - 0xdev
- (**api**) walk every job action after every way authority ends - (d0ac005) - 0xdev
- (**api**) merge the reworked write harness - (5a0b8a7) - 0xdev
- (**api**) attack admin routes and classify revocations that wait - (c7b5c94) - 0xdev
- (**api**) add write fixtures for content, settings and theme routes - (56d167a) - 0xdev
- (**api**) attack session and account admission - (c611ebd) - 0xdev
- (**api**) attack background job authority - (a4c6491) - 0xdev
- (**api**) race revocations against held mutating requests - (0cf3d8b) - 0xdev
- (**backend**) watch the lock waits of the backend the request recorded - (5b87f22) - 0xdev
- (**backend**) record the held request's backend at its check point - (aeb2f7c) - 0xdev
- (**backend**) cover the floor at upload and migrate, and real usage - (0201297) - 0xdev
- (**backend**) pin the allowance refusal in the allowance change test - (5a9b055) - 0xdev
- (**content**) move the <html> attribute tests to their own file - (89fe6e3) - 0xdev
- (**db**) sort a fixed array in the log ordering test - (1f9caa2) - 0xdev
- (**db**) benchmark log pages and counts on both databases - (1108c70) - 0xdev
- (**db**) read the backend of an authorized write in tests - (d0654d8) - 0xdev
- (**db**) expect a hidden scheduled post to answer as missing - (301574d) - 0xdev
- (**db**) pin upload limit boundaries and the no-limit path - (def6393) - 0xdev
- (**db**) make the failed session insert fail on PostgreSQL - (767e87f) - 0xdev
- (**db**) seed old-schema sessions without the second factor column - (cc36b5d) - 0xdev
- (**db**) pin the admission boundary with walking tests - (f83045d) - 0xdev
- (**db**) decode the media presence check on PostgreSQL - (c97d66b) - 0xdev
- (**e2e**) wait longer for a publication to show - (c9c7ca7) - 0xdev
- (**e2e**) wait for the saved address before opening Article settings - (4be9d61) - 0xdev
- (**e2e**) give each file of the make-public tests its own content - (3f5b4c9) - 0xdev
- (**e2e**) wait longer for the editor to open - (7517781) - 0xdev
- (**e2e**) match how links, Retry and publishing work now - (7c505ec) - 0xdev
- (**e2e**) cover tag lists and media tagging - (73d099b) - 0xdev
- (**e2e**) cover media alt text, focal point and decorative images - (3636ca2) - 0xdev
- (**e2e**) expect 404 when purging in a space that does not exist - (8018b41) - 0xdev
- (**e2e**) register a passkey and sign in with it - (7523f5f) - 0xdev
- (**engine**) measure a preview's cost on the runtime thread itself - (b94e420) - 0xdev
- (**engine**) cover a failing second read of the attribute names - (a7dccc1) - 0xdev
- (**engine**) use expect_err for the refused log cursor - (c8cdf17) - 0xdev
- (**engine**) count a delete for an author and leave trashed posts out - (b421ddd) - 0xdev
- (**engine**) pin that a moved post keeps its refused publication time - (9f70c57) - 0xdev
- (**engine**) check Quick Edit after a failed first publication - (04e3880) - 0xdev
- (**engine**) cover both category delete responses for legacy posts - (610699a) - 0xdev
- (**engine**) cover a scheduled post across a failed build start - (b48d072) - 0xdev
- (**engine**) cover byte-preserving source envelope edits - (31204a1) - 0xdev
- (**engine**) bound the open stream shutdown delay - (859d3db) - 0xdev
- (**engine**) finish background category deletes after a timeout - (8372835) - 0xdev
- (**engine**) check lock outcomes without formatting the lease - (b3eb556) - 0xdev
- (**engine**) cover Quick Edit after a failed first publication - (3a1de4f) - 0xdev
- (**engine**) stop two tests from depending on database speed - (6ca05fc) - 0xdev
- (**engine**) read the title of a saved post on Linux - (e8cd6e7) - 0xdev
- (**engine**) clear the refused read before the next round - (6103cac) - 0xdev
- (**engine**) check how long a shutdown waits for open requests - (39f01d3) - 0xdev
- (**engine**) cover a restore and a schedule around a publication - (aaef621) - 0xdev
- (**engine**) hold a category delete inside its write gate task - (d9ad6df) - 0xdev
- (**engine**) walk the category deletions list - (78ecba5) - 0xdev
- (**engine**) cover the time and the block of a post that is published - (e2f8564) - 0xdev
- (**engine**) delete 12,000 posts through a crash with a second writer - (5efdd1d) - 0xdev
- (**engine**) pin the write gate's arrival order - (8031ac0) - 0xdev
- (**engine**) expect the links to a blocked page in one space - (793c212) - 0xdev
- (**engine**) give the uploader a role in the private space - (7d4504c) - 0xdev
- (**engine**) wait for work with a running clock too - (15b1e4a) - 0xdev
- (**engine**) cover private uploads to a name that was used before - (dfc9be0) - 0xdev
- (**engine**) let the clock run after an answer of a silent storage - (34e7849) - 0xdev
- (**engine**) cover which links to a blocked page are listed - (89e0c18) - 0xdev
- (**engine**) reuse names as the account they belong to - (a11973c) - 0xdev
- (**engine**) move a file whose name was used before between storages - (678e325) - 0xdev
- (**engine**) check the storage lock while the file is written - (e977bcc) - 0xdev
- (**engine**) give the record of an earlier file its owner - (121a167) - 0xdev
- (**engine**) take no lock in a test function that returns a result - (1cb721d) - 0xdev
- (**engine**) list no blocked post at the address of a record - (8437ba9) - 0xdev
- (**engine**) wait for the end of an upload before its publication - (ed333e0) - 0xdev
- (**engine**) wait for the project in the S3 version read test - (a50b62d) - 0xdev
- (**engine**) fail instead of hanging when a time limit is missing - (19a1001) - 0xdev
- (**engine**) count the publications of a post in every state - (b78a34d) - 0xdev
- (**engine**) let the author give a blocked post its new time - (961413e) - 0xdev
- (**engine**) use expect_err in the media store tests - (1a3bcbb) - 0xdev
- (**engine**) look for the manifest in the media folder - (e0788f1) - 0xdev
- (**engine**) list the storage move's audit write as checked - (6be82fc) - 0xdev
- (**engine**) find the upload's last write check by its name - (e665514) - 0xdev
- (**engine**) import the media helper in the plain preview test - (00ae645) - 0xdev
- (**engine**) give the receiver tests the upload route's body limit - (c86d4ac) - 0xdev
- (**engine**) read the size of an upload in progress from its file - (d8155f9) - 0xdev
- (**engine**) put both storages of the shared folder test in one folder - (07442ec) - 0xdev
- (**engine**) let the author move its scheduled post - (62b5d13) - 0xdev
- (**engine**) reschedule another author's post as a site administrator - (d7e1f2c) - 0xdev
- (**engine**) expect no time on a wiki post without an author - (137b3ff) - 0xdev
- (**engine**) use the configured second storage in the bucket test - (0f27836) - 0xdev
- (**engine**) cover a refused detail change and a closed name in use - (4b84114) - 0xdev
- (**engine**) cover lost roles and hidden blocked posts - (34d5683) - 0xdev
- (**engine**) cover blocked schedules and hidden media further - (c91a4db) - 0xdev
- (**engine**) cover compressed ranges and escaped video names - (940863e) - 0xdev
- (**engine**) check a video's last source in one place - (ff8cc4e) - 0xdev
- (**engine**) cover uploads whose sign-in check or storage fails - (fe269b2) - 0xdev
- (**engine**) change visibility through the settings endpoint - (7ed8a5f) - 0xdev
- (**engine**) compare the name a repeated upload answers with - (791e34f) - 0xdev
- (**engine**) cover the storage lock of a stalled upload - (60d52e3) - 0xdev
- (**engine**) cover a disconnect while preview files are prepared - (b7d4611) - 0xdev
- (**engine**) preserve storage settings and locks in test sites - (173d885) - 0xdev
- (**engine**) cover passkey and provider handoffs to TOTP - (05e7716) - 0xdev
- (**engine**) cover operator access and retained account settings - (a0fd43d) - 0xdev
- (**engine**) terminate the storage lock release statement - (721673e) - 0xdev
- (**engine**) AVIF uploads through the cleaning worker - (eccc399) - 0xdev
- (**engine**) keep the commit wait going while its connection is held - (d664011) - 0xdev
- (**engine**) build the compiler bench with the source scan module - (1104d02) - 0xdev
- (**engine**) judge the many-posts category delete by its commit - (2bb0f73) - 0xdev
- (**engine**) hold a category delete past its route timeout - (3bd745b) - 0xdev
- (**engine**) use the shared test-only file rule in two more scans - (38adddc) - 0xdev
- (**engine**) scan for parser and archive calls outside their bounds - (73dee4f) - 0xdev
- (**engine**) add resource-bounds attacks through the API router - (8cd0eda) - 0xdev
- (**engine**) accept the table-source snapshot's session-only state - (de0f4e9) - 0xdev
- (**engine**) exempt the bulk media audit writes in their owned bodies - (4d98e32) - 0xdev
- (**engine**) wait for a dropped space update's build request - (c833dab) - 0xdev
- (**engine**) let the dropped mirror test fail on the mirror - (e90e05e) - 0xdev
- (**engine**) show the next claim refuses a revoked bulk move - (46ce852) - 0xdev
- (**engine**) check that owned work outlives a dropped caller - (942a197) - 0xdev
- (**engine**) revoke a bulk move between two of its files - (fd03f60) - 0xdev
- (**engine**) reach a retained media name through a failed audit insert - (36e66cb) - 0xdev
- (**engine**) give the dropped page and privacy tests a buildable site - (2c503c6) - 0xdev
- (**engine**) drop media moves and refused settings writes - (12f54bf) - 0xdev
- (**engine**) drop page, space and media writes after their commit - (b57dfe5) - 0xdev
- (**engine**) scan Git indexes, history and remotes after every write - (fd3a3cd) - 0xdev
- (**engine**) check a private upload over a retained public name - (f15f84f) - 0xdev
- (**engine**) drop write requests part-way and check what they leave - (13ac02e) - 0xdev
- (**engine**) share one shard macro across harness modes - (b4abe95) - 0xdev
- (**engine**) build and pass sakka's tests without default features - (b0120e6) - 0xdev
- (**engine**) give sakka-git and sakka-media hang checks 60 s - (ef584a5) - 0xdev
- (**engine**) bound hang checks with one shared 60 s limit - (da70866) - 0xdev
- (**engine**) retry the loopback test's unconfined control - (6488211) - 0xdev
- (**engine**) gate the Windows test module with a plain cfg(test) - (9e14b7e) - 0xdev
- (**engine**) give the last two fault-worker tests the shared wait - (0579d16) - 0xdev
- (**engine**) check the SVG pool's Busy answer without timing it - (26ddafe) - 0xdev
- (**engine**) check a full upload pool's Busy answer without timing it - (0f5911f) - 0xdev
- (**engine**) keep the parent-death test's record from other launches - (e0df9b6) - 0xdev
- (**engine**) give fault-worker tests a wait that outlasts load - (9cad374) - 0xdev
- (**engine**) tell the revocation's transaction apart without clocks - (bc0b63b) - 0xdev
- (**engine**) attack a plain user's role in the space it acts in - (6d5f15c) - 0xdev
- (**engine**) require every request space field to be declared - (d20bca6) - 0xdev
- (**engine**) prove private covers reach public social cards - (ccff60f) - 0xdev
- (**engine**) declare second spaces in the revocation harness - (55ba370) - 0xdev
- (**engine**) poll the revocation while a released request finishes - (e6aa01b) - 0xdev
- (**engine**) report a stuck revocation before the route timeout - (a8e601a) - 0xdev
- (**engine**) wait for CPU limits by CPU time, not wall time - (89e640a) - 0xdev
- (**engine**) cover an import racing a home Portal save - (e0f3fce) - 0xdev
- (**engine**) return an error from the log buffer instead of unwrapping - (bfc9616) - 0xdev
- (**engine**) cover the end of a wait for a compiler permit - (74e379b) - 0xdev
- (**engine**) make raster tests fail on a broken implementation - (a61cab3) - 0xdev
- (**engine**) cover social card cover and error cases - (71f60eb) - 0xdev
- (**engine**) scan for every public in-process image decode - (913d95c) - 0xdev
- (**engine**) forbid raster decodes outside the confined worker - (300fc51) - 0xdev
- (**engine**) prove the worker's image limits and card mapping - (9234cac) - 0xdev
- (**engine**) cover default ACL inheritance on Linux - (011502b) - 0xdev
- (**engine**) give serial write_after_revocation pools one connection - (527364d) - 0xdev
- (**engine**) cover raster text cuts inside a character - (e505a86) - 0xdev
- (**engine**) print a fixture's run table before releasing its worlds - (e9dc671) - 0xdev
- (**engine**) check that a capture refuses a generated column - (193b0c3) - 0xdev
- (**engine**) refuse PostgreSQL worlds whose rules fire in replica mode - (db6101b) - 0xdev
- (**engine**) see a table a run adds where the table list missed it - (64caaa6) - 0xdev
- (**engine**) keep file modification times in restored worlds - (e14110d) - 0xdev
- (**engine**) drop captured world schemas at release - (e10082c) - 0xdev
- (**engine**) give up dropping a fixture schema held by a lock - (08b0487) - 0xdev
- (**engine**) refuse worlds a PostgreSQL restore cannot rebuild - (963a79e) - 0xdev
- (**engine**) always drop the role the replication-role test creates - (b304d0f) - 0xdev
- (**engine**) join the BLOCKED timeout message of an exclusive gate - (94257ad) - 0xdev
- (**engine**) fail a restore that comes too long after its capture - (6133c64) - 0xdev
- (**engine**) copy a PostgreSQL capture from one snapshot - (89aa980) - 0xdev
- (**engine**) refuse each_run on a fresh_worlds fixture - (3cd43ec) - 0xdev
- (**engine**) state the real connection peak of a restoring fixture - (6e37d7b) - 0xdev
- (**engine**) name the timeout in write_after_revocation panics - (c98190c) - 0xdev
- (**engine**) build fresh worlds for the TOTP confirm fixture - (a198e22) - 0xdev
- (**engine**) restore one built world per run in write_after_revocation - (ef75724) - 0xdev
- (**media**) cover changes to a file another server took over - (6cac7a8) - 0xdev
- (**media**) a link in place of a file is not a missing file - (695b41f) - 0xdev
- (**sakka**) give the walk's world-changing tests copies of one world - (ed424e7) - 0xdev
- (**sakka**) check permit counts after a cancelled or shut-down wait - (5259df5) - 0xdev
- (**sakka**) read the commit a repairing legacy restore writes - (5853601) - 0xdev
- (**sakka**) check that a refused move names the category - (336bac0) - 0xdev
- (**sakka**) reach the reservation check in the case-alias test - (a8e43d1) - 0xdev
- (**sakka**) give each trash fixture statement its own bind list - (e3e05a2) - 0xdev
- (**sakka**) cover setting a record post to draft from the post list - (bf9083c) - 0xdev
- (**sakka**) move the stored published input with a moved record post - (9451075) - 0xdev
- (**sakka**) run the log capture check in its own process - (d664fe1) - 0xdev
- (**sakka**) refuse a new post at a case alias of a reserved route - (761f46c) - 0xdev
- (**sakka**) move the trash restore tests into their own module - (096a71b) - 0xdev
- (**sakka**) capture log lines that other threads reached first - (6c39276) - 0xdev
- (**sakka**) drop a /media check that passes for any missing file - (cdf2e3b) - 0xdev
- (**sakka**) check variant and scoped remote covers answer alike - (0a34f50) - 0xdev
- (**sakka**) check the account named in media batch audit rows - (ab0c99c) - 0xdev
- (**sakka-content**) drop home render tests the section page path covers - (7bc76ba) - 0xdev
- (**sakka-db**) capture a test database and make copies of it - (9299b7c) - 0xdev
- (**sakka-db**) compare definitions in the PostgreSQL copy guard - (f8ff963) - 0xdev
- (**sakka-db**) report a failed template build instead of retrying it - (636f5f3) - 0xdev
- (**sakka-db**) list the held orphan first in the sweep lock test - (5eeaa44) - 0xdev
- (**sakka-db**) sweep only names of the fixture form - (470ee0a) - 0xdev
- (**sakka-db**) test the orphan grace at a chosen time - (0908793) - 0xdev
- (**sakka-db**) say what keeps the shared-database firewall schema - (134e9e2) - 0xdev
- (**sakka-db**) hold the legacy firewall schema across its reopen - (6fbc564) - 0xdev
- (**sakka-db**) keep fixture pool connections open for the pool's life - (cc06b51) - 0xdev
- (**sakka-db**) copy PostgreSQL fixtures from a migrated template - (d09550b) - 0xdev
- (**sakka-db**) drop each orphaned fixture schema in one sweeper - (143b10e) - 0xdev
- (**sakka-db**) copy SQLite fixtures from one migrated image - (2503231) - 0xdev
- (**sakka-db**) reuse one content database in the firewall limit test - (35acb95) - 0xdev
- (**sakka-db**) cover a space restore beside the home Portal row - (ef5494f) - 0xdev
- (**scripts**) check both workspace test passes - (22540ea) - 0xdev
- (**scripts**) name the compiler probe for the S3 storage tests - (9c0e20b) - 0xdev
- (**scripts**) run sakka's own tests of S3 storages - (7ef2970) - 0xdev
- (**scripts**) drop a pre-push test that repeats another - (137b6ed) - 0xdev
- (**web**) keep the seeded encode row on the first Logs page - (0586935) - 0xdev
- (**web**) check the empty Logs page next to a source error again - (939bf9a) - 0xdev
- (**web**) seed an audit entry for each logs layout check - (741a7e2) - 0xdev
- (**web**) verify saved wiki contributors before reloading - (9a072e8) - 0xdev
- (**web**) check the full wiki document after autosave - (8593776) - 0xdev
- (**web**) wait for contributor updates on the edited wiki page - (dbb7598) - 0xdev
- (**web**) verify wiki moves and rollback on cycle rejection - (e7dee7f) - 0xdev
- (**web**) match wiki autosaves and parent updates - (575aedd) - 0xdev
- (**web**) verify specific note saves and forward links - (2b066aa) - 0xdev
- (**web**) verify the missing wiki page request returns 404 - (6e73337) - 0xdev
- (**web**) cover a failed first group in a multi-file upload - (a7d388b) - 0xdev
- (**web**) match the published post and require valid retry IDs - (22ace36) - 0xdev
- (**web**) load category deletions in space privacy tests - (f75650a) - 0xdev
- (**web**) preserve pending title saves after a refused rename - (1a89c8e) - 0xdev
- (**web**) move the tests of asked-for saves to their own file - (294716c) - 0xdev
- (**web**) compare the positions of names in the wiki page tree - (d7efe2b) - 0xdev
- (**web**) use a set clock for text saved before a button - (bf20037) - 0xdev
- (**web**) find the theme card before deleting it - (1d07069) - 0xdev
- (**web**) check the theme card after a delete - (2657879) - 0xdev
- (**web**) read the source files once in the text colour checks - (ac9d899) - 0xdev
- (**web**) cover a background category delete end to end - (5b255ae) - 0xdev
- (**web**) drop the Enter steps that could not fail - (ef9dd9c) - 0xdev
- (**web**) cover an article whose first publication failed - (5479048) - 0xdev
- (**web**) cover a save that is refused while a post is being published - (f015085) - 0xdev
- (**web**) give the editor page test the state its head reads - (833f2f9) - 0xdev
- (**web**) cover more changes that a save may or may not go over - (e8d14c4) - 0xdev
- (**web**) cover a button on a post that fewer people may read by now - (3d2672d) - 0xdev
- (**web**) cover a chosen visibility and time after the post changed - (b8ed9c5) - 0xdev
- (**web**) cover the decisions about a save as tables - (5dd2c9c) - 0xdev
- (**web**) allow the fixed colours of the editor's error bar - (acd2a59) - 0xdev
- (**web**) count the English texts after one was removed - (db3f056) - 0xdev
- (**web**) clear unused storage answers between upload tests - (50a2778) - 0xdev
- (**web**) read the options of the open row menu only - (3026db6) - 0xdev
- (**web**) tell the visibility tests which kind of space they save in - (b4266a9) - 0xdev
- (**web**) allow more time for three checks on Woodpecker - (0b7e168) - 0xdev
- (**web**) account for the removed note deletion prompt - (0467f1d) - 0xdev
- (**web**) find the space again after returning to the list - (0337e64) - 0xdev
- (**web**) wait for publication before checking the request log - (1131f17) - 0xdev
- (**web**) trash the draft as its author before removing users - (2015069) - 0xdev
- (**web**) find the picker menu through its listbox ID - (42c2089) - 0xdev
- (**web**) account for the storage and Trash messages - (be1face) - 0xdev
- (**web**) click the empty padding in the theme footer - (adac254) - 0xdev
- (**web**) restore space policies after each permissions case - (5f9bda3) - 0xdev
- (**web**) give media usage fixtures distinct image contents - (0c98653) - 0xdev
- (**web**) check a gallery image's touch targets in the section editor - (ff14445) - 0xdev
- (**web**) share the 44px touch-target check between editor specs - (9335dc1) - 0xdev
- (**web**) measure a labelled input by its label in the block editor spec - (c0f9998) - 0xdev
- (**web**) check the remix editor's focal point picker in its layout spec - (c19affe) - 0xdev
- (**web**) load the app's merged messages in the search index test - (4965a57) - 0xdev
- (**web**) give the router tests' useAuth mocks the check fields - (c2ccabd) - 0xdev
- (**web**) cover 500 and 429 in the signed-in user retry test - (00cab4b) - 0xdev
- (**web**) check UI dates in two languages instead of stubbing navigator - (ac1ae2f) - 0xdev
- (**web**) wait for the server's write lock when seeding e2e databases - (8385b06) - 0xdev
- (**web**) flag static fills that hide a bound state fill - (7145930) - 0xdev
- (**web**) expect one fill utility on the selected media card - (0c6c569) - 0xdev
- (**web**) expect one fill utility on the active media space - (ecdad9d) - 0xdev
- (**web**) expect one fill utility on the active history entry - (da9f94d) - 0xdev
- (**web**) expect one fill utility on the media visibility toggle - (503e657) - 0xdev
- (**web**) expect unselected tag filter rows to take the accent tint on hover - (26d0a56) - 0xdev
- (**web**) expect a hover outline on tinted controls without a hover fill - (66f1d30) - 0xdev
- (**web**) expect the critical storage figure in the danger text colour - (b564930) - 0xdev
- (**web**) expect the address rename input on the warning tint - (53a6849) - 0xdev
- (**web**) expect the Paired card style label as the amber Badge - (4472c28) - 0xdev
- (**web**) expect the bundle star on the warning tint - (bfe1e55) - 0xdev
- (**web**) expect dark and high contrast colours on the homepage tile - (2f2a6d6) - 0xdev
- (**web**) expect a selected media backend drawn like the All button - (4a33275) - 0xdev
- (**web**) expect remove buttons on hovered rows to take the danger tint - (4ba627e) - 0xdev
- (**web**) expect the users card Delete button on the danger tint - (b8d470a) - 0xdev
- (**web**) expect a frozen bundle's toggle on the warning tint - (338c00a) - 0xdev
- (**web**) expect a private file's visibility toggle on the warning tint - (5674346) - 0xdev
- (**web**) expect the active Light button on the warning tint - (985f5bd) - 0xdev
- (**web**) expect the theme component override count as a Badge - (8909edf) - 0xdev
- (**web**) expect the component inheritance chips as Badges - (d44cc24) - 0xdev
- (**web**) expect the decoration placement chips as Badges - (30627cc) - 0xdev
- (**web**) expect the delete category draft chip as the draft Badge - (33f2d45) - 0xdev
- (**web**) expect the media card chips as Badges - (1981463) - 0xdev
- (**web**) expect the snippet type chip as a Badge - (a71d349) - 0xdev
- (**web**) expect the history panel change types as Badges - (a59ac10) - 0xdev
- (**web**) expect the command palette kind chips on Badge colours - (75a5731) - 0xdev
- (**web**) expect a teal Badge variant - (3fbe613) - 0xdev
- (**web**) expect the tag filter rows on the status tints - (bffaf82) - 0xdev
- (**web**) check filter pills draw admin fills and text colours - (e44ce5f) - 0xdev
- (**web**) check the status tints for notices and danger hovers - (2135ee0) - 0xdev
- (**web**) check draft space pages show the Draft badge - (07b8abd) - 0xdev
- (**web**) check text colours do not fall back from undefined tokens - (9fac288) - 0xdev
- (**web**) check success text on the accent tint - (77e8598) - 0xdev
- (**web**) check a published space page shows the Published badge - (a33a8f8) - 0xdev
- (**web**) check no admin text is drawn in a fixed colour - (876d760) - 0xdev
- (**web**) click the boundary between two Logs table cells - (e34bb64) - 0xdev
- (**web**) build the relative module id on the fixture's own drive - (ad891f5) - 0xdev
- (**web**) expect the TOTP date in the UI language, not the system's - (83695c6) - 0xdev
- (**web**) check text on the accent tint uses the accent text colour - (d4b6332) - 0xdev
- (**web**) check badge text on hovered rows and badge fill bases - (e332b2a) - 0xdev
- (**web**) check badge, chip and status text contrast in every theme - (1e16e67) - 0xdev
- (**web**) upload a real cover in the card source test - (3d3a22c) - 0xdev
- (**web**) find the editor status bar by a test id - (d46ee0b) - 0xdev
- (**web**) start the phone theme test from the auto theme mode - (d38a50f) - 0xdev
- (**web**) name the theme reset test after unpublished changes - (57f98da) - 0xdev
- (**web**) require the menu row to be fully on screen - (533f76a) - 0xdev
- (**web**) say why the space name is checked after the resize - (1975930) - 0xdev
- (**web**) scroll the Invitations table with a sideways wheel - (c2fd103) - 0xdev
- (**web**) create and reach a space from the phone menu - (ddbd8c2) - 0xdev
- (**web**) switch the admin theme from the phone menu - (0e74a74) - 0xdev
- (**web**) switch the admin theme from a desktop-width window - (e52122f) - 0xdev
- (**web**) test rail creation in a short window, not a phone - (ac87c15) - 0xdev
- (**web**) find the active view in the phone menu at 320px - (4afcb66) - 0xdev
- (**web**) check the phone menu and Layout's side navigation - (2bcbaa2) - 0xdev
- (**web**) read the theme editor status for unpublished changes - (a0d956b) - 0xdev
- (**web**) find the account settings titles as page headings - (8c9f0dd) - 0xdev
- (**web**) check the Invitations columns past the panel scroll into view - (48a4556) - 0xdev
- (**web**) check Fit available space against the preview area width - (7d07d25) - 0xdev
- (**web**) quote the left edge test name so the spec parses - (7180709) - 0xdev
- (**web**) check the Invitations table fits beside the details panel - (8a6ff24) - 0xdev
- (**web**) revoke the invitations the layout checks seed - (0fdbc53) - 0xdev
- (**web**) rebuild after the Pages focus ring check in an afterEach - (b37d6ef) - 0xdev
- (**web**) check Fit available space against the preview frame width - (dbb3100) - 0xdev
- (**web**) prove a failed theme save keeps the edit unpublished - (fa6f12b) - 0xdev
- (**web**) stub the home Portal page in the redirect test - (22d7aa8) - 0xdev
- (**web**) read Unpublished changes for a home edit saved after Publish - (df8a185) - 0xdev
- (**web**) rebuild after the focus ring check deletes its page - (345e39e) - 0xdev
- (**web**) wait for the rebuild before checking a deleted page - (d760f46) - 0xdev
- (**web**) find the spaces search and New space in the page - (7430756) - 0xdev
- (**web**) find the new theme Create button by its exact name - (59a87ec) - 0xdev
- (**web**) read the theme editor's publish status - (9094c2b) - 0xdev
- (**web**) give the role select check a member to look at - (0c8834c) - 0xdev
- (**web**) measure the Layout preview against the editor area - (6fb341f) - 0xdev
- (**web**) wait for the invitations API answer after a reload - (3f91f1a) - 0xdev
- (**web**) check the top bar tab focus ring above phone width - (fdefa5f) - 0xdev
- (**web**) compare touch target heights in whole layout units - (1e7dea6) - 0xdev
- (**web**) find the Your settings headings in the page header - (5fde649) - 0xdev
- (**web**) bundle only the client and contracts in the client test - (96be3a4) - 0xdev
- (**web**) check the home Portal panes and phone navigation as built - (76e35f4) - 0xdev
- (**web**) tighten the home Portal e2e checks and restores - (4b1fabb) - 0xdev
- (**web**) move e2e specs off the removed home sections API - (567d1f5) - 0xdev
- (**web**) cover the home Portal draft and publish in e2e - (c11a314) - 0xdev
- (**web**) cover the RowMenu click wiring - (da7eb3b) - 0xdev
- (**web**) skip the popover polyfill in node-environment tests - (d554aba) - 0xdev
- (**web**) install the popover polyfill for every test - (f9d8c97) - 0xdev
- (**web**) find the allowance dialog by its <dialog> element - (18d0981) - 0xdev
- (**web**) cover writers' upload usage and refusals end to end - (edb39be) - 0xdev
- (**web**) check the /write refusal ends in one full stop - (148ded7) - 0xdev
- (**web**) share the noise PNG and file drop e2e helpers - (b13b2e4) - 0xdev
- (**web**) wait for upload usage before asserting the site line is gone - (edde537) - 0xdev
- (**web**) cover upload limits end to end - (e8e57a7) - 0xdev
- (**web**) read the source tree asynchronously in two tests - (c150c49) - 0xdev
- (**web**) count the command palette's name among the locale keys - (ff7c434) - 0xdev
- (**web**) scope the dialog Tab checks and cover the forced Escape - (47e9a2d) - 0xdev
- (**web**) test the media preview against clicks a browser can make - (9a0a965) - 0xdev
- (**web**) find the move modal through its dialog role - (26b5aec) - 0xdev
- (**web**) expect no stored capabilities on local encoding jobs - (317a5d6) - 0xdev
- record where the inline style filter bounds the CSS parser - (345b691) - 0xdev
- send every route the names a file system reads otherwise - (85aac4b) - 0xdev
- check the honeypot plan of the query the logs really run - (3d38905) - 0xdev
- attack sign-in providers and the escaping of built pages - (d6eef97) - 0xdev
- add an opt-in diagnostic for overlapping video claims - (742a8ce) - 0xdev
- diagnose overlapping local video claims on one source - (d6e67d1) - 0xdev
- compare the storage tests with real answers and texts - (2b19590) - 0xdev
- use the published signature format for repair fixtures - (78a9d42) - 0xdev
- compare a refused merge's file tags with those stored before it - (be37be7) - 0xdev
- pin the 500 for Ribotag errors and list where each can come from - (a1f1a1b) - 0xdev
- run the category delete attacks in the one-worker pass - (3dc7d6f) - 0xdev
- check the PostgreSQL test role before the postgres scope runs - (2dd74de) - 0xdev
- fake lstat only for web/node_modules in forget-windows tests - (37625b7) - 0xdev
- copy every script module into the test runner fixtures - (286b846) - 0xdev
- check that _web.py does not import the dev server module - (94153f1) - 0xdev
- pin the upload allowance route's audit action - (7e2c7c1) - 0xdev
- split the audit failure mode into one test per fixture shard - (319716d) - 0xdev
- pin the audit actions each harness route writes - (23b5d3e) - 0xdev
- follow an audit write's result through blocks and helpers - (b7c5240) - 0xdev
- skip test-only functions whose signature has a comma - (0bd2caa) - 0xdev
- exempt only the one crawler audit write the scan allows - (c919f99) - 0xdev
- check the failed sign-in row's action and resource - (8b79820) - 0xdev
- show a record's post.publish row commits with its publication - (c31db99) - 0xdev
- cover media deletes whose account is deleted after the claim - (fec2b4d) - 0xdev
- drop two sign-in audit row tests that passed by timing - (75d1133) - 0xdev
- read the audit harness's control rows once, without waiting - (22be91e) - 0xdev
- flag audit writes whose error is dropped or spawned - (007490c) - 0xdev
- fail when an audit write can be lost while its change stands - (885c3aa) - 0xdev
- exempt /packages from the read access walk - (44dc241) - 0xdev
#### Build system
- (**deps**) pin baitai to a147cea for AVIF cleaning - (a155230) - 0xdev
- (**deps**) drop the unused events package - (f54aa45) - 0xdev
- (**deps**) refuse npm package versions younger than 7 days - (537a7d1) - 0xdev
- (**deps**) drop the unused rquickjs dependency - (4a8c485) - 0xdev
- (**web**) load mood-web as its own chunk - (51f216f) - 0xdev
- embed web files without their timestamps - (86a3cf6) - 0xdev
- exempt four advisory fixes from the release age check - (a8ca035) - 0xdev
- take the baitai crates from their own repository - (5bad842) - 0xdev
- run editor browser specs in a Playwright container - (2b29361) - 0xdev
- build the frontend in the container for dev runs - (451d778) - 0xdev
- run web tests, audit and contracts in the container - (e0e89b1) - 0xdev
- pin the CI tools built with Rust 1.100.0 - (7384c84) - 0xdev
- move to Rust 1.100.0 - (2f7fc86) - 0xdev
- compile sakka-git and mamori only with the serve feature - (1fbf549) - 0xdev
#### Continuous Integration
- give the release check four hours - (d197e2d) - 0xdev
- keep trying to download the dependencies for 45 minutes - (3bb6b67) - 0xdev
- unpack nasm on Windows with Python - (1da1eda) - 0xdev
- run the Rust tests and clippy on Windows on GitHub - (30aa35c) - 0xdev
- run the browser tests on GitHub - (8373320) - 0xdev
- test a branch whose files equal those of main - (8f72b1d) - 0xdev
- stop checking the secrets of a push pipeline that no longer exists - (e2c8420) - 0xdev
- run every release check on GitHub but the browser tests - (9143d4a) - 0xdev
- run the script tests on GitHub for every file they read - (3c356e1) - 0xdev
- test main on GitHub, and every branch without a difference from it - (c7ace0d) - 0xdev
- run Codeberg's pipeline only for releases and by hand - (4f6bf06) - 0xdev
- run every Linux check on GitHub for pushed branches - (42343a1) - 0xdev
- fetch the dependencies once for GitHub's test jobs - (03cbc70) - 0xdev
- start GitHub's test containers with an init process - (d51a85b) - 0xdev
- run the binaries' PostgreSQL tests on GitHub too - (429b703) - 0xdev
- run the binaries' SQLite tests on GitHub - (57a1c6f) - 0xdev
- compile fewer times on CircleCI - (c273476) - 0xdev
- run the binaries' unit tests on CircleCI - (9107b91) - 0xdev
- install nasm in the x86-64 steps that build the engine - (f9945f5) - 0xdev
- test sakka without default features in the release check - (53c46b9) - 0xdev
- update runner tests and help text for the sakka-media s3 pass - (de1d3d2) - 0xdev
- test and lint sakka-media with s3 in the local release check - (530d02b) - 0xdev
- pin the first compile cache snapshots - (942f967) - 0xdev
- pin sccache 0.19.0 - (769a369) - 0xdev
- check the push pipeline's secrets before main is pushed - (97fb3cb) - 0xdev
- read the compile cache in the Rust build steps - (6edcafc) - 0xdev
- restore and upload compile cache snapshots - (d0a56ea) - 0xdev
- build sccache 0.19.0 as a prebuilt tool - (575a022) - 0xdev
- install psql in the release check's PostgreSQL bin test steps - (cdb2c27) - 0xdev
- admit the template connections in the PostgreSQL test budget - (bf59728) - 0xdev
- raise the push time checks to 40 minutes - (be2b83b) - 0xdev
- run the Rust steps when clippy.toml changes - (9d3e5c2) - 0xdev
- say the time check measures each workflow, with first-estimate budgets - (4e09c69) - 0xdev
- fail a pipeline that runs past its time budget - (d3888e9) - 0xdev
- run the sakka-db PostgreSQL tests only when their inputs change - (df457b4) - 0xdev
- lint with clippy on Codeberg and in the local release check - (0c50d2f) - 0xdev
- run the heavy test suites only in the local release check - (1d285ff) - 0xdev
- lint the web app in test-web - (20778cc) - 0xdev
- cap the test workers of the steps that run side by side - (d59b34c) - 0xdev
- run the PostgreSQL tests side by side after one build - (4edc753) - 0xdev
- run the SQLite binary tests in three parallel steps - (d724fc0) - 0xdev
- run the PostgreSQL tests in a workflow of their own - (5ad0f0b) - 0xdev
- add a step script that waits for another workflow of the pipeline - (9aeba70) - 0xdev
- check the secrets of every workflow file Woodpecker reads - (7d5c240) - 0xdev
#### Refactoring
- (**api**) move revocation kinds out of the harness runner - (f844242) - 0xdev
- (**api**) move the registration tests to auth/tests/register.rs - (cd552a2) - 0xdev
- (**backend**) move the route coverage tests into their own file - (31e29bc) - 0xdev
- (**backend**) share the size unit between the size formatters - (e24f7b7) - 0xdev
- (**backend**) move the users handler tests to their own file - (3b9c6f4) - 0xdev
- (**content**) move the social card tests into their own file - (d16eb64) - 0xdev
- (**content**) move the media space scope rule to sakka-content - (5b4ad22) - 0xdev
- (**db**) share the audit event visibility filter - (5f1f525) - 0xdev
- (**db**) one effective allowance rule for enforcement and usage - (7f2ea2b) - 0xdev
- (**db**) name upload and writer audit actors without wrappers - (819f344) - 0xdev
- (**db**) take a WriteTransaction in audit::lock_actor - (97ffd87) - 0xdev
- (**db**) document audit::log and name upload audit actors plainly - (3bcdfeb) - 0xdev
- (**db**) name the checked actor in writer audit rows - (de40d85) - 0xdev
- (**db**) build the pool writers requests no longer use for tests - (02d2bcb) - 0xdev
- (**db**) let allowance and usage reads join a transaction - (51fe83e) - 0xdev
- (**db**) one SQL visibility predicate for spaces, posts and media - (3ed1444) - 0xdev
- (**db**) move the raw session, account and token inserts to tests - (7f2e0f7) - 0xdev
- (**db**) move the users test module to users/tests.rs - (6f87eef) - 0xdev
- (**engine**) keep the private file rule in one function - (21230dc) - 0xdev
- (**engine**) decide who may read a media file in one place - (31faf7a) - 0xdev
- (**engine**) share the draft form of a live text - (4e83949) - 0xdev
- (**engine**) rank each visibility by name - (4be8da6) - 0xdev
- (**engine**) share the child-process test helpers - (07ed59e) - 0xdev
- (**engine**) move the publish time checks to their own module - (583f353) - 0xdev
- (**engine**) count blocked posts in all spaces only - (f2aa75c) - 0xdev
- (**engine**) split the filename claims by topic - (9794589) - 0xdev
- (**engine**) shorten the upload's folder and store steps - (23283f1) - 0xdev
- (**engine**) name the media upload route in one place - (f5c98b4) - 0xdev
- (**engine**) move the preview handler tests to their own file - (2903658) - 0xdev
- (**engine**) make the per-account slot table reusable - (db7e3ec) - 0xdev
- (**engine**) move the preloaded graph input to its own file - (4c0438f) - 0xdev
- (**engine**) move OIDC claim validation into its own module - (d6ea257) - 0xdev
- (**engine**) move the category scan into its own file - (0aa19b5) - 0xdev
- (**engine**) give a migration alias and a test local clear names - (b07b8a4) - 0xdev
- (**engine**) move minimal_config out of the serve-only builder tests - (d084baa) - 0xdev
- (**engine**) move the revocation wait out of the harness - (9570ecb) - 0xdev
- (**engine**) drop the home text CSS rule no markup uses - (b946783) - 0xdev
- (**engine**) create themes as full copies - (dc5614e) - 0xdev
- (**engine**) share the Portal script checks and catalog choices - (2a74223) - 0xdev
- (**engine**) clear clippy lints in Linux-only modules - (70e31b8) - 0xdev
- (**engine**) share table lists only between PostgreSQL worlds - (555c02c) - 0xdev
- (**media**) keep stored-variant paths in sakka-media - (aeb462d) - 0xdev
- (**sakka**) share world copying between the walk and revocation tests - (4a87b45) - 0xdev
- (**sakka**) move the walk world's seeding into its own module - (41b146e) - 0xdev
- (**sakka**) recheck an empty migration's admin in grant_authority - (8822f93) - 0xdev
- (**sakka**) share the media row loop of local and remote reads - (fb2ed58) - 0xdev
- (**sakka**) check a cover's other space before its file - (37b309f) - 0xdev
- (**sakka**) isolate social card cover-row tests - (7a22915) - 0xdev
- (**sakka-content**) remove the legacy home page renderer - (a3b8e6c) - 0xdev
- (**sakka-db**) move PostgreSQL fixture setup into its own module - (92fefc0) - 0xdev
- (**sakka-db**) remove the home sections build setting reader - (13a9a91) - 0xdev
- (**scripts**) tidy the sakka-db inputs check - (3e58085) - 0xdev
- (**serve**) mount the reader routes from one function - (8a9d214) - 0xdev
- (**web**) move the categories of a space into a component - (a3d1b47) - 0xdev
- (**web**) remove the unused log source clients - (1fc1be7) - 0xdev
- (**web**) remove leftovers of the section style page - (820e1a0) - 0xdev
- (**web**) keep the theme editor's variable groups together - (61919f5) - 0xdev
- (**web**) remove the unused section CSS rekey helper - (260d7ce) - 0xdev
- (**web**) delete the section style page - (a60ed36) - 0xdev
- (**web**) drop a line that no longer changes the rename field - (77df573) - 0xdev
- (**web**) move the category API calls into their own module - (a3a0b53) - 0xdev
- (**web**) move the decisions about a save into their own module - (56bb599) - 0xdev
- (**web**) move the schedule dialog into a component of its own - (450b8ee) - 0xdev
- (**web**) drop the rules for an emptied time in notes and wiki pages - (307863a) - 0xdev
- (**web**) move theme, card and section reads out of the API client - (5a326aa) - 0xdev
- (**web**) move media settings types into their own module - (f6e56b9) - 0xdev
- (**web**) drop unused colour classes from the content type filter - (406330f) - 0xdev
- (**web**) drop the width condition of the compact rail - (52ab421) - 0xdev
- (**web**) remove the home sections editor leftovers - (bd2dfa9) - 0xdev
- (**web**) remove the home sections editor and its client calls - (08e218d) - 0xdev
- (**web**) build OptionSelect on the mood-web combobox - (fe78e47) - 0xdev
- (**web**) share the size unit and the allowance minimum - (0cb6d05) - 0xdev
- (**web**) share the upload usage bar - (e20d0d1) - 0xdev
- (**web**) name the read batch size and keep linked .vue files - (ce3eefe) - 0xdev
- (**web**) remove palette and theme code the modal change made dead - (3c13a83) - 0xdev
- (**web**) let mood-web keep modals open and unmount silently - (1955588) - 0xdev
- (**web**) render LSP docs with own Markdown code instead of marked - (91b97ce) - 0xdev
- (**web**) move popovers to mood-web - (4d7f68a) - 0xdev
- (**web**) call the WebAuthn API without @simplewebauthn/browser - (5589d8e) - 0xdev
- (**web**) move native and overlay modals to mood-web - (462dca0) - 0xdev
- (**web**) build BaseModal and EditorDialog on mood-web - (3339b63) - 0xdev
- remove the unused hero preview route and its client - (bcaec1f) - 0xdev
- keep the dev container's pasta settings in _web.py - (f34fed1) - 0xdev
- move the just web command line to its own module - (cf3c8e2) - 0xdev
- move the dev server's pasta settings and process group helper - (944e26f) - 0xdev
- split the web runner tests by topic - (63db88b) - 0xdev
- share the WSL command prefix between local checks - (5d1398d) - 0xdev
- move baitai key commands and account deletion to modules - (4a5dd89) - 0xdev
#### Miscellaneous Chores
- (**engine**) number the category delete migration 0139 - (79aacd7) - 0xdev
- (**engine**) declare the lock order tests as test code to clippy - (aee56bd) - 0xdev
- (**web**) generate the contract of a saved post - (5590e5f) - 0xdev
- (**web**) update mood-web to 0.7.0 - (867efe5) - 0xdev
- (**web**) vendor mood-web 0.3.0 - (7af0b15) - 0xdev
- (**web**) vendor mood-web from the domus monorepo - (c365a29) - 0xdev
- (**web**) vendor mood-web 0.2.1 - (c41f9d1) - 0xdev
- (**web**) vendor mood-web 0.2.0 - (fb5b007) - 0xdev
- (**web**) vendor mood-web 0.1.4 - (202f2dd) - 0xdev
- (**web**) vendor mood-web 0.1.3 - (b4ae36a) - 0xdev
- generate the contracts for left-out addresses - (5c951d1) - 0xdev
- generate the contracts for the category deletion count - (7f6617e) - 0xdev
- integrate the paged logs list - (0b78f9f) - 0xdev
- integrate the settings response after a save - (15850a5) - 0xdev
- integrate the opt-in for unconfined video tools - (c2ff612) - 0xdev
- integrate current main into the next batch - (d7d9053) - 0xdev
- sync the Logs branch with category deletion on main - (6fca45d) - 0xdev
- integrate current main for the combined category checks - (0863457) - 0xdev
- integrate current main for the combined category checks - (eac19c7) - 0xdev
- integrate current main for the combined category checks - (eeddaa9) - 0xdev
- integrate current main for the combined category checks - (22aaca9) - 0xdev
- integrate current main for the combined category checks - (c114add) - 0xdev
- integrate the current test coverage and binary test groups - (049b54a) - 0xdev
- include Quick Edit publication regression coverage - (9cef627) - 0xdev
- integrate the current main before validating space editing - (c457c0d) - 0xdev
- integrate confirmation dialog keyboard focus fixes - (b920bf4) - 0xdev
- integrate private space storage safeguards - (e3efec1) - 0xdev
- integrate background category deletion with local main - (a4b1ad8) - 0xdev
- regenerate the settings contracts - (49ea33e) - 0xdev
- regenerate the API schemas and types - (e7ffc79) - 0xdev
- regenerate the API schemas and types - (f0593c6) - 0xdev
- regenerate the API schemas and types - (610ab17) - 0xdev
- merge the batch media status fixes - (35148c9) - 0xdev
- update vendored secret store script - (c528a68) - 0xdev
- merge review fixes for the test fixtures - (4aab283) - 0xdev
- merge faster test fixtures - (df7dc7d) - 0xdev
- merge waiting for a free compiler during site builds - (02afa9d) - 0xdev
- merge refusal of slugs the site build cannot load - (9f65293) - 0xdev
- merge media moves as their own audit event - (55e262f) - 0xdev
- merge the admin UI review fixes and the engine home head - (d91c815) - 0xdev
- merge the social card contrast fix - (92bde8e) - 0xdev
- merge the cross-scope media and cover fixes - (32cc357) - 0xdev
- merge the loopback test retry - (eca3a67) - 0xdev
- merge the pool busy test fixes - (d500075) - 0xdev
- merge the parent-death test fix - (61921c2) - 0xdev
- merge the media backend restart badge - (84e93a2) - 0xdev
- merge the release-check fixes - (62c7dc5) - 0xdev
- merge the release-check fixes - (0a428d5) - 0xdev
- merge main into the cross-scope fixes - (47f1948) - 0xdev
- merge the fast Codeberg CI - (2853b72) - 0xdev
- merge main into the fast-CI branch - (b554a9c) - 0xdev
- merge the revocation harness route timeout fixes - (0153ecd) - 0xdev
- merge the CPU-limit test waits - (774e58b) - 0xdev
- merge raster decoding in a confined child process - (b461041) - 0xdev
- merge the write-after-revocation lock watch fix - (b09b02b) - 0xdev
- merge the admin UI fixes for 1.0 - (3db4830) - 0xdev
- merge the CI test worker cap - (87a71d6) - 0xdev
- merge the CI engine test split - (6a20cd0) - 0xdev
- merge the vue-i18n update - (38f9473) - 0xdev
- remove the generated contracts of the removed home endpoints - (4bd7eb8) - 0xdev
- merge main into the raster worker branch - (20044d3) - 0xdev
- merge the Linux clippy fixes - (118e764) - 0xdev
- merge the PostgreSQL test connection fix - (77ce450) - 0xdev
- regenerate the baitai jobs schema for the new baitai pin - (978700c) - 0xdev
- merge the baitai claim check - (f61291f) - 0xdev
- merge main into the baitai claim check - (83666d9) - 0xdev
- merge the read access work - (8de11cd) - 0xdev
- merge the npm hardening work - (ca368f0) - 0xdev
- merge main into the npm hardening branch - (cb39f06) - 0xdev
- merge main into the read access work - (63a3c1d) - 0xdev
- merge the baitai crates from their own repository - (06ad58b) - 0xdev
- merge upload limits - (4eda9be) - 0xdev
- merge audit rows into the transaction of the change they record - (cfb1840) - 0xdev
- merge main into the npm hardening branch - (2efb0a9) - 0xdev
- merge main into the audit row work - (1be74c3) - 0xdev
- merge the credential rechecks in account writes and job admission - (50beb9f) - 0xdev
- merge the hub event relay reconnect fixes - (0bd5014) - 0xdev
- merge the outbound HTTP timeouts - (b6a8d24) - 0xdev
- merge the faster write_after_revocation fixtures - (b064ef8) - 0xdev
- merge the PostgreSQL CI workflow - (9c7d2e5) - 0xdev
- merge the write_after_revocation follow-ups - (b491df6) - 0xdev
- merge the write_after_revocation world reuse - (8f15d20) - 0xdev
- merge the PostgreSQL write recheck fixes - (535478c) - 0xdev
- merge the write authority rechecks - (dcea8ab) - 0xdev
- merge main into the write recheck work - (b19b321) - 0xdev
- merge the session admission fixes - (4bdb9fc) - 0xdev
- merge the background job authority fixes - (ccbefe3) - 0xdev
- merge main into the write recheck branch - (8e215d6) - 0xdev
- merge main (Rust 1.100.0) into the write recheck branch - (07ff945) - 0xdev
- merge the job authority branch into session admission - (cdb9aa3) - 0xdev
- merge main into the read access branch - (076be80) - 0xdev
- merge main into the session admission branch - (68a965a) - 0xdev
- merge main into the job authority branch - (c5142dd) - 0xdev
- merge main (Rust 1.100.0) into the read access branch - (1328848) - 0xdev
- merge main (Rust 1.100.0) into the session admission branch - (a2edef2) - 0xdev
- merge main (Rust 1.100.0) into the job authority branch - (48fb256) - 0xdev
- merge the move to Rust 1.100.0 - (42df8fa) - 0xdev
- inherit the workspace license in every crate - (5217eb3) - 0xdev
- merge the second batch of write recheck fixtures - (af99225) - 0xdev
- merge the write recheck fixtures - (c6b6a5c) - 0xdev
- make clippy reject ureq calls that set no timeout - (271a969) - 0xdev
#### Style
- (**api**) format the write-after-revocation harness - (ea9e320) - 0xdev
- (**engine**) format source envelope and scheduling tests - (8a0b229) - 0xdev
- (**engine**) wrap two doc comments of blocked schedules - (808af40) - 0xdev
- (**engine**) format the upload changes - (0f940f0) - 0xdev
- (**engine**) format the media address changes - (96cd249) - 0xdev
- (**engine**) format the account and storage changes - (7dc9fd7) - 0xdev
- (**engine**) format the category delete step - (06c9a0f) - 0xdev
- (**engine**) format the write_after_revocation snapshot code - (babafdd) - 0xdev
- (**serve**) format the reader route table - (b12497f) - 0xdev
- (**themes**) put the image rules' declarations on their own lines - (f24a413) - 0xdev
- use ok_or and map where nothing is computed - (2ddc1ff) - 0xdev
- restore spacing in the web output link list - (2f1f07c) - 0xdev
- format the hub capability check and its record test - (adde493) - 0xdev
- fix the lints clippy 1.100 reports - (cb7fb6b) - 0xdev

- - -
## 1.0.0-rc.29 - 2026-11-23
#### Features
- (**scripts**) refuse release tags while Woodpecker lacks a secret - (71c8e36) - 0xdev
#### Bug Fixes
- (**api**) give up on a package index that never answers - (3d63a64) - 0xdev
- (**ci**) keep the test database's shared memory out of /dev/shm - (5fde3c0) - 0xdev
- (**ci**) fetch the advisory database once, with retries - (2cfcfab) - 0xdev
- (**ci**) update time in the cyclonedx lockfile for RUSTSEC-2026-0009 - (e43bbcf) - 0xdev
- (**ci**) update url in the CI tool lockfiles for RUSTSEC-2026-0592 - (510f7a2) - 0xdev
- (**ci**) say when a prebuilt pin no longer matches its inputs - (88a9ed5) - 0xdev
- (**deps**) update url to 2.5.9 for RUSTSEC-2026-0592 - (1abe952) - 0xdev
- (**release**) make a version again after its failed tag is deleted - (81eae54) - 0xdev
- (**scripts**) end a stalled secret listing with one time-limit line - (b94ede9) - 0xdev
- (**web**) stop the composition test racing two real timers - (6562177) - 0xdev
#### Performance Improvements
- (**ci**) run the test database without flushing to disk - (6d9ec90) - 0xdev
- optimize Argon2 and SQLite in debug and test builds - (ef65171) - 0xdev
- build SQLite without its memory-statistics lock - (d9fed36) - 0xdev
#### Tests
- (**css**) measure long-sheet work by growth, not by seconds - (9b742b0) - 0xdev
- (**serve**) limit native.rs reads only for responses that never end - (1ce2974) - 0xdev
- (**web**) time the 20,000-line comparison against a shorter one - (5d8fda7) - 0xdev
- (**web**) make two e2e tests independent of earlier tests - (45aa636) - 0xdev
- keep the engine tests off the live package index - (8629b80) - 0xdev
#### Continuous Integration
- pin the cargo-vet and cargo-cyclonedx builds - (c68e6d3) - 0xdev
- pin the Tinymist build for the current build patch - (e6dda04) - 0xdev
#### Refactoring
- (**css**) move the vendored parser tests out of nesting/tests.rs - (682ed97) - 0xdev
#### Miscellaneous Chores
- merge the composition test and advisory fetch fixes - (9777953) - 0xdev
- merge the url advisory fix and same-version releases - (cb239ee) - 0xdev
- merge the Woodpecker secret check and test fixes - (7384382) - 0xdev

- - -
## 1.0.0-rc.28 - 2026-11-21
#### Features
- (**content**) add date module that keeps chrono's formats - (cc80748) - 0xdev
- (**db**) upgrade existing editor posts to the draft and version model - (f57ccf6) - 0xdev
- (**db**) allocate post revisions from a counter that never repeats - (56bc616) - 0xdev
- (**editor-syntax**) recognise image and video calls as media blocks - (2ec6427) - 0xdev
- (**editor-syntax**) show apostrophes and quotes as plain text - (8f7e4fd) - 0xdev
- (**engine**) build the post file in its own WASM module - (23d1a51) - 0xdev
- (**engine**) refuse requests meant for another signed-in user - (b9be0ad) - 0xdev
- (**engine**) add the paste preference to the settings manifest - (f2c927e) - 0xdev
- (**engine**) render post previews in the space theme - (7537288) - 0xdev
- (**web**) say when a download from the signed-out dialog has the text only - (9719851) - 0xdev
- (**web**) say when held edits were dropped and keep their text - (546334d) - 0xdev
- (**web**) show Applying edits in the footer while input waits - (b87c1c0) - 0xdev
- (**web**) show what is not saved when the post page signs out - (f04fed8) - 0xdev
- (**web**) write a post's browser copy again after another tab signs out - (1592ca4) - 0xdev
- (**web**) keep why the post page's session gate closed - (72c8311) - 0xdev
- (**web**) tell another signed-in user apart from an ended session - (88010a4) - 0xdev
- (**web**) name the post page's user when it asks for an LSP ticket - (85b0f84) - 0xdev
- (**web**) name the post page's user on every request it sends - (962d721) - 0xdev
- (**web**) open blog posts in the visual editor - (14ea8d9) - 0xdev
- (**web**) show where media is used and filter by post - (e8e4a78) - 0xdev
- (**web**) let authors choose what Ctrl+V pastes - (c8ae3d7) - 0xdev
- (**web**) show Profile and editor settings under one navigation - (7d5a047) - 0xdev
- (**web**) tell the author when the published copy changed elsewhere - (2dce1ee) - 0xdev
- (**web**) add cover, licence, pinned and parent post to post settings - (bead0c9) - 0xdev
- (**web**) show published versions and drafts with their changes - (358a763) - 0xdev
- (**web**) show the post preview in the site theme - (dfd5618) - 0xdev
- (**web**) publish with a version note and unpublish - (5fb80e9) - 0xdev
- (**web**) show live and draft status in the post header - (8bb5ef9) - 0xdev
- (**web**) show the save state with Retry and Sign in - (83178e8) - 0xdev
- (**web**) save drafts to the server after typing stops - (89b6def) - 0xdev
- (**web**) tell the server whether a save was automatic - (7da9e3a) - 0xdev
- (**web**) compare two Typst sources line by line - (92118da) - 0xdev
- (**web**) translate the post page strings - (59f688c) - 0xdev
- (**web**) insert YouTube videos and video files - (909fd43) - 0xdev
- (**web**) upload dropped and pasted images into the post - (90933bb) - 0xdev
- (**web**) edit image alignment, size, alt text and caption - (4f11979) - 0xdev
- (**web**) insert images from the media library - (bcab92e) - 0xdev
- (**web**) upload media with progress and name pasted pictures - (0ee1c8d) - 0xdev
- (**web**) insert media calls with their sakka import - (b2944c8) - 0xdev
- (**web**) change one image argument without touching the rest - (4cbe75c) - 0xdev
- (**web**) show images and video in the writing view - (823fc76) - 0xdev
- (**web**) accept media blocks from the parser - (555b25c) - 0xdev
- (**web**) paste paragraphs and formatting into the writing view - (79eebb6) - 0xdev
- (**web**) read paragraphs and formatting from the clipboard - (470a979) - 0xdev
- (**web**) bold and italic across runs and paragraphs - (44d4ad2) - 0xdev
- (**web**) join and delete across paragraphs in the writing view - (ecf0997) - 0xdev
- (**web**) compute source edits across runs and paragraphs - (0f28931) - 0xdev
- (**web**) translate table sizes and table import errors - (378070b) - 0xdev
- (**web**) translate the writing editor strings - (fa79ab2) - 0xdev
- upgrade the files of existing editor posts at startup - (054964c) - 0xdev
- reuse identical uploads and number files whose name is taken - (f934afc) - 0xdev
- list published versions and draft slots and compare them - (7da00f4) - 0xdev
- add unpublish, discard and a publish note - (e5cd8c9) - 0xdev
- publish outside edits of a post's file and unpublish deleted files - (ad74da0) - 0xdev
- export every published post to its file and commit it - (4a157e9) - 0xdev
- open posts from their file and create the record on first save - (1e079fe) - 0xdev
- give new posts an address row and follow the title until publish - (970303a) - 0xdev
- keep every published version and report a post's status - (5d3f8f6) - 0xdev
- keep at most five draft slots per post and prune old revisions - (e12c84a) - 0xdev
#### Bug Fixes
- (**content**) remove a cleared front matter field with its whole line - (0cf1aa0) - 0xdev
- (**db**) count scheduled revisions in the media list's usage - (d62dfe4) - 0xdev
- (**db**) keep schedules on saved revisions when media is renamed - (13d99b6) - 0xdev
- (**db**) skip an adopted post that already has a published source - (f9a0408) - 0xdev
- (**db**) keep the Posts list working after unpublish and outside edits - (64a2f95) - 0xdev
- (**db**) let deletes and purges share an address with a newer post - (ecd7867) - 0xdev
- (**db**) check one post's export when recording a file edit - (ff08ff7) - 0xdev
- (**db**) treat a post with a legacy baseline as published - (0e666a8) - 0xdev
- (**db**) follow a title only to an address the renderer accepts - (111b598) - 0xdev
- (**db**) move a followed address only with a new revision - (56ab9b4) - 0xdev
- (**db**) stop following the title once publishing is requested - (63e6501) - 0xdev
- (**db**) answer a replayed save with the status of its own revision - (885811d) - 0xdev
- (**db**) let a save skip a schedule row the schedule tick holds - (51f1b62) - 0xdev
- (**deps**) update libz-sys to 1.1.33 for RUSTSEC-2026-0544 - (241460e) - 0xdev
- (**deps**) update zip to 9.0.5 for RUSTSEC-2026-0548 - (acff462) - 0xdev
- (**deps**) update quinn-udp to 0.5.16 for RUSTSEC-2026-0538 - (d291e08) - 0xdev
- (**deps**) update quinn-proto to 0.11.19 for two advisories - (faae545) - 0xdev
- (**deps**) update ammonia to 4.1.9 for RUSTSEC-2026-0533 - (be40e0b) - 0xdev
- (**editor-syntax**) read shorthands in a caption as their characters - (e0b8bd7) - 0xdev
- (**editor-syntax**) treat renamed imports and assignments as bindings - (47ef3a8) - 0xdev
- (**editor-syntax**) drop a redundant escape from the URL case - (c27da3a) - 0xdev
- (**engine**) write security descriptors through as_mut_ptr - (92bec1e) - 0xdev
- (**engine**) compare an id_token's exp without overflowing - (da3912c) - 0xdev
- (**engine**) keep the cause when a post page preview fails - (d4a74d0) - 0xdev
- (**engine**) keep the body preview when the themed page cannot render - (7cfcbca) - 0xdev
- (**git**) log once when the commit loop has stopped - (ec85b12) - 0xdev
- (**git**) return from a commit wait when the commit loop has stopped - (a74164f) - 0xdev
- (**sakka-media**) keep the pre_exec hook free of allocation - (0db3f40) - 0xdev
- (**scripts**) read path dependencies from Cargo.toml, not cargo - (50bb0ac) - 0xdev
- (**scripts**) follow path dependencies for the WASM source fingerprint - (a70e31d) - 0xdev
- (**web**) run one download at a time from the signed-out dialog - (4da9b32) - 0xdev
- (**web**) give each syntax worker instance one kind of request - (235983b) - 0xdev
- (**web**) name the worker script when the post file worker does not load - (c2d0f62) - 0xdev
- (**web**) save the text when the post file takes too long - (a979e0f) - 0xdev
- (**web**) download the whole post file from the signed-out dialog - (cf6f12c) - 0xdev
- (**web**) count and list changed settings in the signed-out dialog - (a50e8b0) - 0xdev
- (**web**) keep a file post's browser copy findable after a sign-out - (cf73e9a) - 0xdev
- (**web**) keep a paragraph after a Divider at the end of a list - (0ef69cd) - 0xdev
- (**web**) write Divider on lines of its own from inside a paragraph - (8e43721) - 0xdev
- (**web**) draw the signed-out frame above the editor's contents - (b929ae3) - 0xdev
- (**web**) send toolbar commands to the writing view in order - (4a5185c) - 0xdev
- (**web**) keep input sent while the writing view waits for a parse - (e580a48) - 0xdev
- (**web**) open a paragraph at a gap caret on Enter and paste - (95e87be) - 0xdev
- (**web**) keep a stale unstyle refusal silent - (90a04ea) - 0xdev
- (**web**) give the Paragraph style the same heading edit as Backspace - (fb5eccd) - 0xdev
- (**web**) unstyle a first quote written as #quote([said]) - (c483a9a) - 0xdev
- (**web**) keep the next line a paragraph when a first block is unstyled - (bf1bb00) - 0xdev
- (**web**) keep a body of one empty heading or quote as that block - (6cb421c) - 0xdev
- (**web**) Backspace at the start of a first heading or quote unstyles it - (44bd264) - 0xdev
- (**web**) end the list where Divider, Quote or a Typst block goes in - (ff603f5) - 0xdev
- (**web**) declare the parser's synchronous loader for the tests - (7811be1) - 0xdev
- (**web**) keep the writing view editable over a body with no text - (0eecce5) - 0xdev
- (**web**) skip whole-body encodes a keystroke does not need - (9f6e9d9) - 0xdev
- (**web**) keep the hidden import while any Typst after it remains - (f5f1454) - 0xdev
- (**web**) start a paragraph when typing beside a picture with no text - (3f0f17c) - 0xdev
- (**web**) put the body-start caret at the first text past a picture - (d2d3a6a) - 0xdev
- (**web**) leave import statements out of the word count - (6462a37) - 0xdev
- (**web**) move the import up instead of writing a second one - (581254a) - 0xdev
- (**web**) write a typed trailing space plainly whatever follows it - (1310151) - 0xdev
- (**web**) keep the hidden import while any call it imports remains - (260c235) - 0xdev
- (**web**) keep fast keys typed into an import-only post - (1a83833) - 0xdev
- (**web**) paste into an import-only post on a line of its own - (e85aab7) - 0xdev
- (**web**) run writing-view toolbar commands through the view's guards - (3ac01d7) - 0xdev
- (**web**) build the body-start gap caret without an internal API - (37626b9) - 0xdev
- (**web**) put a caret, not a selected block, at the body's start - (9c07771) - 0xdev
- (**web**) read the Typst caret's style only while that view shows - (70f1fde) - 0xdev
- (**web**) start the licence search text after its icon - (bff722b) - 0xdev
- (**web**) close the Insert menu on Escape wherever the focus is - (7a5482b) - 0xdev
- (**web**) keep the sakka.typ import out of the writing view - (dd57244) - 0xdev
- (**web**) show the caret block's style in the paragraph style control - (2e4d394) - 0xdev
- (**web**) move from the title to the body on Enter - (f13b84e) - 0xdev
- (**web**) write a typed space plainly once text follows it - (7f2d2c9) - 0xdev
- (**web**) hold Publish in the comparison dialog during uploads - (cbd5fb0) - 0xdev
- (**web**) pause the publication status check while signed out - (445289b) - 0xdev
- (**web**) require the session gate where post requests are built - (12f5aaf) - 0xdev
- (**web**) act only on the newest answer to who is signed in - (738de32) - 0xdev
- (**web**) send every post page request through one session check - (8e0f0c9) - 0xdev
- (**web**) let uploads hold only publishing on the post page - (0119b5c) - 0xdev
- (**web**) send the Typst editor on /write to sign in after a 401 - (1767662) - 0xdev
- (**web**) close the media preview first on Escape, show its buttons - (5b75528) - 0xdev
- (**web**) tidy post page dates, labels, lists and clipboard reads - (8827e5c) - 0xdev
- (**web**) keep paste and picture removal from joining a list item - (224417e) - 0xdev
- (**web**) focus Insert, not Remove, after a video file is chosen - (e7b0609) - 0xdev
- (**web**) hold publishing and warn on closing while files upload - (4b8c758) - 0xdev
- (**web**) link the text the writer sees, not its Typst source - (8281c9e) - 0xdev
- (**web**) read a post's state, not its draft flag, in three lists - (74c0493) - 0xdev
- (**web**) keep /write open when the session ends - (2846fc7) - 0xdev
- (**web**) give segmented controls 44 px targets on phones - (ac7d489) - 0xdev
- (**web**) give the media "Used in" button a 44 px target on phones - (fde5051) - 0xdev
- (**web**) fit the post page and its dialogs on a phone - (04a1fbf) - 0xdev
- (**web**) offer every post in the media Post filter - (1580113) - 0xdev
- (**web**) list drafts and private posts in the media Post filter - (7fdebfd) - 0xdev
- (**web**) continue bulk delete and move past a failed post - (393666c) - 0xdev
- (**web**) fit the status pill without widening the Posts table - (c20410f) - 0xdev
- (**web**) delete the post the Posts status browser test creates - (3ad90e2) - 0xdev
- (**web**) count drafts and show dates from the server status - (2b515f3) - 0xdev
- (**web**) show the live status of posts in the Posts list - (6988e89) - 0xdev
- (**web**) stack the account details on phones - (f0a2ff2) - 0xdev
- (**web**) keep the user settings section in the URL - (f907c81) - 0xdev
- (**web**) label the floating button search result Profile - (4c7f782) - 0xdev
- (**web**) open posts the visual editor cannot read in the Typst editor - (84faf06) - 0xdev
- (**web**) keep the author's note when a refused publish is retried - (283e45e) - 0xdev
- (**web**) list the mocked live version only on the published page - (6581a30) - 0xdev
- (**web**) make the licence and parent post targets 44 px on phones - (e918ebe) - 0xdev
- (**web**) stretch the post list to the Parent post row - (1e5a777) - 0xdev
- (**web**) read old cover addresses and keep focus on the cover row - (8e11bbd) - 0xdev
- (**web**) open the post list directly from Parent post - (fd50c3a) - 0xdev
- (**web**) show a custom licence and name the licence field - (bd5d412) - 0xdev
- (**web**) show Unpublish only for a saved published post - (82abcb4) - 0xdev
- (**web**) give the Versions list and content one shared height - (3602136) - 0xdev
- (**web**) close Versions when a restore ends with a notice - (1160dda) - 0xdev
- (**web**) move between the Versions tabs with the arrow keys - (49262b2) - 0xdev
- (**web**) name the Versions preview frame Saved article preview - (bde4505) - 0xdev
- (**web**) load older published versions where the reader is looking - (e8961ff) - 0xdev
- (**web**) keep each Versions failure with the part that failed - (35955bf) - 0xdev
- (**web**) give large comparisons a shorter time limit - (7e8fdd7) - 0xdev
- (**web**) draw long comparisons in batches as they scroll into view - (991dc7e) - 0xdev
- (**web**) hold the preview's size while the themed page loads - (3c20ba0) - 0xdev
- (**web**) keep no page address from a reply after the preview closed - (52f587f) - 0xdev
- (**web**) keep a failed or unedited address change from touching a post - (bc6bc48) - 0xdev
- (**web**) move a post only when its address field was edited - (c75d872) - 0xdev
- (**web**) keep publish and unpublish current after a refusal - (48adb4f) - 0xdev
- (**web**) keep the audience in the first publish dialog - (1288898) - 0xdev
- (**web**) finish a discard as asked and keep status actions working - (221584e) - 0xdev
- (**web**) show post page dates in one language and compare unsent text - (fd2a188) - 0xdev
- (**web**) write nothing to the browser after logout clears it - (0e0a9a2) - 0xdev
- (**web**) stop every browser copy write once logout goes ahead - (6be7322) - 0xdev
- (**web**) clear unsaved post copies from the browser at logout - (0a8dac1) - 0xdev
- (**web**) keep the page address until a cancelled leave has settled - (6e69966) - 0xdev
- (**web**) answer the leave question when the editor closes - (7994cf2) - 0xdev
- (**web**) let a save made while leaving finish without moving the page - (180dc56) - 0xdev
- (**web**) ask before leaving a new post that has no title - (eb49d8f) - 0xdev
- (**web**) remove an older browser copy without writing over it - (194f15e) - 0xdev
- (**web**) remove an older browser copy after a failed write - (ebe045d) - 0xdev
- (**web**) remove the browser copy once a save has reached the server - (c54a686) - 0xdev
- (**web**) keep a browser copy only while it differs from the server - (0f87842) - 0xdev
- (**web**) keep a signed-out post page from saving as anyone else - (5d03d3f) - 0xdev
- (**web**) let a page stay open when a request finds the user signed out - (5c9e8fa) - 0xdev
- (**web**) send text typed while a save was retried - (729e868) - 0xdev
- (**web**) move the page to the post address after an automatic save - (4132b96) - 0xdev
- (**web**) compare whole lines so blank lines line up - (36f20ea) - 0xdev
- (**web**) let each editor host name the dialog close button - (f7b1de9) - 0xdev
- (**web**) mark the text box read-only while the post is loading - (e1f72e1) - 0xdev
- (**web**) keep Shift+Arrow presses made right after focusing the text - (812bb92) - 0xdev
- (**web**) check both sides of a bold marker next to an edit - (a842c2f) - 0xdev
- (**web**) refuse typing that would glue a bold marker to a letter - (a747ee2) - 0xdev
- (**web**) refuse edits that would glue a bold marker to a letter - (153ccfa) - 0xdev
- (**web**) refuse text that would turn a bold marker into a letter - (7b630c7) - 0xdev
- (**web**) keep the picture panel inside the window - (2eb322d) - 0xdev
- (**web**) refuse a paste that would leave bold text unclosed - (c5d80a5) - 0xdev
- (**web**) keep the picture panel inside the editor area - (9617691) - 0xdev
- (**web**) keep a pasted heading or list when it fills an empty line - (7329d66) - 0xdev
- (**web**) add a chosen video after the caret while the view catches up - (739d712) - 0xdev
- (**web**) draw upload placeholders where the file will be added - (0a647ef) - 0xdev
- (**web**) accept files dropped on pictures, tables and upload placeholders - (3bfd1d7) - 0xdev
- (**web**) keep pasted Word text and name pasted pictures the server accepts - (f1ce7bd) - 0xdev
- (**web**) add a dropped file where it was dropped while the view catches up - (e52181d) - 0xdev
- (**web**) apply an image change only to the picture it was made for - (99d6332) - 0xdev
- (**web**) settle the image panel on the source after each change - (5b45c07) - 0xdev
- (**web**) keep the image panel placed, readable and undoable - (0c965ad) - 0xdev
- (**web**) apply image changes in order while the view catches up - (20c5a9f) - 0xdev
- (**web**) insert after a selected picture and pin the caret rules - (c6bdda0) - 0xdev
- (**web**) give odd and simultaneous uploads valid names - (7bf846f) - 0xdev
- (**web**) keep dots in an upload name that has no media extension - (ebac441) - 0xdev
- (**web**) send uploads under a name the server accepts - (acca18e) - 0xdev
- (**web**) keep labels on their element when inserting media - (20cf2af) - 0xdev
- (**web**) refuse a paragraph split that would start a list or heading - (4058811) - 0xdev
- (**web**) keep the indentation of the block after a removed image - (9932fe0) - 0xdev
- (**web**) leave a blank line where a removed media block was - (42ce4c0) - 0xdev
- (**web**) keep the paragraph break when removing a media block - (ff8bb4e) - 0xdev
- (**web**) move media offsets when a mark edit adds an escape - (47a686c) - 0xdev
- (**web**) move media and import offsets with local edits - (be65fe6) - 0xdev
- (**web**) tell a missing image from one that could not load - (1ed933d) - 0xdev
- (**web**) scan src .ts icon classes in builds rooted outside web/ - (cea5d24) - 0xdev
- (**web**) keep media source and argument ranges inside their call - (3013244) - 0xdev
- (**web**) refuse pastes whose block would run past a line ending - (3ac98db) - 0xdev
- (**web**) keep line endings after a pasted block and encode marks once - (c4e12db) - 0xdev
- (**web**) keep pasted bold and italic out of the middle of words - (c0850fa) - 0xdev
- (**web**) keep minus signs and cross-paragraph brackets as they were - (61fd7c8) - 0xdev
- (**web**) escape what new delimiters could join and keep link brackets apart - (75a81cf) - 0xdev
- (**web**) keep bold edits minimal and bracket pairs intact - (aa1e542) - 0xdev
- (**web**) keep any blank run off a line start after a deletion - (cece2a4) - 0xdev
- (**web**) report a stale merged block as a stale revision - (3fcb59d) - 0xdev
- (**web**) refuse line breaks in code and keep blanks off line starts - (a86d10d) - 0xdev
- (**web**) allow deleting a Typst box that holds comment syntax - (3ebdf65) - 0xdev
- (**web**) keep retained text's display at deletion and mark joints - (dfc0dc0) - 0xdev
- (**web**) judge escapes by the raw source next to the text - (339d6b5) - 0xdev
- (**web**) escape typed text only where Typst needs it - (82a17ca) - 0xdev
- (**web**) translate the writing view's unavailable message - (6c3943b) - 0xdev
- (**web**) keep a file post's draft session unguessable - (af9b4cc) - 0xdev
- (**web**) warn about unsaved changes before deleting an article - (5459ebf) - 0xdev
- (**web**) tell the author to sign in again when a save gets 401 - (898772e) - 0xdev
- list posts whose scheduled revision uses a media file - (477e28d) - 0xdev
- list an unpublished post with its draft title - (3e3d73e) - 0xdev
- leave exported posts' files to the build at startup - (28d4232) - 0xdev
- find renamed media in one pass and test the skipped posts - (cc2db24) - 0xdev
- rewrite editor posts and drafts when a media file is renamed - (626be04) - 0xdev
- find media references after a stray quote in a post - (0240cdb) - 0xdev
- count drafts when showing where a media file is used - (4f999a5) - 0xdev
- let a retried upload finish under its own name - (6612e06) - 0xdev
- show the live status of editor posts in the Posts list - (9536104) - 0xdev
- let quick edit, bulk actions and git restore work on editor posts - (21cf213) - 0xdev
- keep category changes from claiming other posts' addresses - (8b74c61) - 0xdev
- let category changes carry editor posts and their drafts - (5ac5622) - 0xdev
- delete recorded posts through the reference guard - (f4661dc) - 0xdev
- carry an unpublished legacy post's public copy when it moves - (b8aaaa1) - 0xdev
- move recorded posts with their shares, contributors and links - (c73f422) - 0xdev
- refuse discard and unpublish while a publish is queued - (0dc59e0) - 0xdev
- retry a build when public content changed while it ran - (fa57585) - 0xdev
- remove a post's old file from the git mirror when a publish moves it - (53116f6) - 0xdev
- let a file post's first save keep its tables, address and recovery - (a6085c5) - 0xdev
- save managed posts whose titles have no Latin letters - (1c8a47e) - 0xdev
- report a used address on first save without locking the editor - (ff01908) - 0xdev
#### Performance Improvements
- (**db**) index receipts and schedule requests by post - (2c4d1f0) - 0xdev
- (**web**) skip the marker check when no edit touches a marker - (6067617) - 0xdev
- (**web**) read the post body for uploads only while one is shown - (71d643a) - 0xdev
- skip unchanged post files before opening a transaction - (29169ae) - 0xdev
#### Documentation
- (**engine**) document every public item in sakka-source - (7096f1e) - 0xdev
#### Tests
- (**content**) pin that index_value maps its output to itself - (b321424) - 0xdev
- (**db**) check that release keeps a post something still uses - (14bf335) - 0xdev
- (**editor-syntax**) read ~ and -? in a caption as characters - (f66e8aa) - 0xdev
- (**engine**) stop asserting a publication's status after quick edit - (43bcc60) - 0xdev
- (**engine**) use expect_err and slice::from_ref in tests - (455da73) - 0xdev
- (**engine**) count the paste preference in the settings round trip - (621e78b) - 0xdev
- (**sakka-content**) use expect_err in the virtual input tests - (8a6ed58) - 0xdev
- (**scripts**) import the build script so its tests load on Python 3.11 - (849b1b9) - 0xdev
- (**web**) restore the download spies after each signed-out test - (77aa54d) - 0xdev
- (**web**) cover the syntax worker's shared parser load - (ecbc452) - 0xdev
- (**web**) pass the test signal in the language server tests - (aa02b84) - 0xdev
- (**web**) stop a timed-out test before it uses the next test's stubs - (3cbe331) - 0xdev
- (**web**) load module graphs before the timed tests - (917ac3b) - 0xdev
- (**web**) type after a Divider in a paragraph in the browser - (96740e5) - 0xdev
- (**web**) check the post page when another user signs in - (4d5f13e) - 0xdev
- (**web**) follow the signed-out dialog in the sign-out e2e spec - (b855f03) - 0xdev
- (**web**) check the post page over random sign-in sequences - (10f72b1) - 0xdev
- (**web**) type straight after commands while the parser is held back - (fd57edb) - 0xdev
- (**web**) check the post page's publish status checks name its user - (e8ccc0c) - 0xdev
- (**web**) run the editor browser specs with just test editor-browser - (d502b63) - 0xdev
- (**web**) check Divider and Quote in a list made with the toolbar - (8d600bd) - 0xdev
- (**web**) delete a lone Typst box selected whole - (535f671) - 0xdev
- (**web**) make two sakka.typ import tests able to fail - (7910d76) - 0xdev
- (**web**) drop route meta from the session-end tests - (a49b84e) - 0xdev
- (**web**) wait for the editor to read a clicked caret - (81ef955) - 0xdev
- (**web**) expect focus on Insert after a video file is chosen - (e77fdf2) - 0xdev
- (**web**) make post page checks able to fail, tidy phone and fixtures - (6ab2a48) - 0xdev
- (**web**) cover writing and publishing a post end to end - (10668b8) - 0xdev
- (**web**) pin how scheduled rows follow the server status - (cc1c11b) - 0xdev
- (**web**) name the Profile settings section in the wiki spec - (9002e7d) - 0xdev
- (**web**) check the Profile section's search anchors - (23eab3b) - 0xdev
- (**web**) check version counts and schedule states in post settings - (ef36309) - 0xdev
- (**web**) prove Versions previews the selected published version - (26b622c) - 0xdev
- (**web**) cover expanded folds and new texts in batched comparisons - (c872889) - 0xdev
- (**web**) hold the first save until the preview request is seen - (97476cb) - 0xdev
- (**web**) expect the refused frame load in the themed-page test - (5a865f0) - 0xdev
- (**web**) add the page address to mocked preview replies - (28a6d8a) - 0xdev
- (**web**) split the post page editor tests by topic - (07cb4d8) - 0xdev
- (**web**) keep the local-draft test untitled until Save draft - (5147b97) - 0xdev
- (**web**) hold the parser in the read-only text box test - (8613887) - 0xdev
- (**web**) wait for the editor to read each caret move - (7f27117) - 0xdev
- (**web**) prove every edit path goes through the marker check - (c63ef36) - 0xdev
- (**web**) expect the unescaped "!" in the parser proof - (305aa9a) - 0xdev
- (**web**) read the parser's projection fixtures in web tests - (2b116ec) - 0xdev
- (**web**) benchmark editing work on a 4 MiB article - (4b681e1) - 0xdev
- (**web**) reload the editor fixture from the last saved draft - (15cb193) - 0xdev
- (**web**) share the visual editor browser harness - (7236472) - 0xdev
- (**web**) check the whole writing editor source for blog terms - (408045b) - 0xdev
- keep far-future posts scheduled in references and destinations - (76194ca) - 0xdev
- name the unchanged-file test for the lock it checks - (151a4c0) - 0xdev
- hold the publication queue lock in the unchanged-file test - (7cd04c1) - 0xdev
- move the post access tests into their own module - (a822371) - 0xdev
#### Build system
- (**web**) rewrite only the API contracts that changed - (14d9fe8) - 0xdev
- add a clippy subject to just check - (7a3fb0f) - 0xdev
#### Continuous Integration
- run the editor WASM build script tests in test-engine - (fa62b38) - 0xdev
- build the two editor WASM modules side by side - (630ff1d) - 0xdev
- check Rust formatting with cargo fmt - (b67130e) - 0xdev
- run the editor browser specs beside the tag builds - (1341307) - 0xdev
- build only the sakka package in the release builds - (88adac7) - 0xdev
- pin the builds of wasm-bindgen and the audit and SBOM tools - (1596ff4) - 0xdev
- reuse pinned builds of wasm-bindgen and the audit and SBOM tools - (87660ab) - 0xdev
- pin cargo-deny 0.20.2 and cargo-audit 0.23.0 - (72c0ad9) - 0xdev
- pin the Tinymist build for rustc 1.94.1 - (3ced1bc) - 0xdev
- reuse a pinned Tinymist build from Codeberg's package registry - (eaa9eec) - 0xdev
- run the engine binaries' unit tests beside test-browser - (2807194) - 0xdev
- build the SBOM in its own step beside the release builds - (2b5d1d4) - 0xdev
- build Tinymist with every CPU of the agent - (3352d57) - 0xdev
- give test-engine-postgres its own Cargo target directory - (3e74142) - 0xdev
#### Refactoring
- (**baitai-hub**) read the clock through std - (b870087) - 0xdev
- (**content**) read publication dates through the date module - (ab51e6d) - 0xdev
- (**db**) replace remaining chrono uses - (6a460b2) - 0xdev
- (**db**) let post document helpers take any write transaction - (4c39211) - 0xdev
- (**db**) split the row move out of relocate_in - (c283192) - 0xdev
- (**db**) record the draft publish hash in one place - (2adeefd) - 0xdev
- (**editor-syntax**) fix the crate's clippy warnings - (116e7d5) - 0xdev
- (**engine**) move the post source format into sakka-source - (4c48c42) - 0xdev
- (**engine**) replace remaining chrono uses - (e52d47e) - 0xdev
- (**engine**) make owned() an unsafe fn - (7a592d1) - 0xdev
- (**engine**) clear clippy lints in post exports and upgrades - (5eebb8f) - 0xdev
- (**engine**) use is_multiple_of in the default ACL check - (c8f454f) - 0xdev
- (**engine**) pass the descriptor pointer to Destroy by reference - (1c791bf) - 0xdev
- (**engine**) move cleanup::finish above its test module - (7655aa0) - 0xdev
- (**engine**) write three negated conditions without the outer not - (67f026e) - 0xdev
- (**engine**) collapse nested ifs into let chains - (8a6bcf5) - 0xdev
- (**engine**) drop borrows and derefs the compiler already makes - (c508716) - 0xdev
- (**engine**) share request edits and contributor records in post routes - (7783bb3) - 0xdev
- (**git**) print commit times through the date module - (3ba25b1) - 0xdev
- (**sakka-db**) clear clippy lints in post documents - (f30a6df) - 0xdev
- (**sakka-db**) bind firewall timestamps by value - (96cf36e) - 0xdev
- (**sakka-db**) drop a Copy clone and a one-char push_str in tests - (1e891a5) - 0xdev
- (**sakka-db**) collapse nested ifs into let chains - (3da4489) - 0xdev
- (**sakka-db**) pass transactions to connection helpers as tx - (c76b433) - 0xdev
- (**sakka-db**) split post index tests by topic - (0858293) - 0xdev
- (**sakka-editor-syntax**) replace unwrap with expect in projection - (5e682dc) - 0xdev
- (**web**) share the post file reply with the test worker - (8b3b064) - 0xdev
- (**web**) move the blank-line count of list blocks to a module - (d1ec6de) - 0xdev
- (**web**) clear the writing view's eslint errors - (a3f3b66) - 0xdev
- (**web**) save Blob downloads through one helper - (3ed49f4) - 0xdev
- (**web**) move the writing view adapter's types and helpers out - (8665336) - 0xdev
- (**web**) split the media page by topic - (e45773c) - 0xdev
- (**web**) drop the page jump from the user settings search - (d10e8f3) - 0xdev
- (**web**) move the profile page into a settings section - (91569cb) - 0xdev
- (**web**) move the preview frame into its own component - (d349093) - 0xdev
- (**web**) define the file draft salt key in one place - (63a8644) - 0xdev
- (**web**) move the media adapter tests to their own file - (aa183aa) - 0xdev
- (**web**) share the shortcut key test between editor and panel - (615eec9) - 0xdev
- (**web**) keep media extension lists in one shared module - (b1c9194) - 0xdev
- (**web**) move the 401 sign-out into signedOut() - (b031a0d) - 0xdev
- (**web**) read YouTube links and video names in one place - (c5f7ed1) - 0xdev
- (**web**) give the language server a document path - (034023c) - 0xdev
- (**web**) render the post page notice from one component - (2fc779b) - 0xdev
- (**web**) split the writing editor from the post page - (d767f12) - 0xdev
- (**web**) move the media API calls out of client.ts - (ee1f85b) - 0xdev
- clear clippy lints from the move to jiff - (ef40645) - 0xdev
- pass scheduler times as jiff Timestamp - (5c765fc) - 0xdev
- replace unwrap outside tests with expect or ? - (02b7501) - 0xdev
- return errors instead of panicking in fallible functions - (563d280) - 0xdev
- document every unsafe block with a SAFETY comment - (047158c) - 0xdev
- give every allow attribute a reason - (ea7c285) - 0xdev
- write early-exit matches as let-else - (a8a92dd) - 0xdev
- take raw pointers with &raw instead of casting a borrow - (5c4c922) - 0xdev
- write widening casts as From conversions - (d795ab4) - 0xdev
- end statements that return unit with a semicolon - (96d9ae8) - 0xdev
- drop allows for a lint the workspace already allows - (1a50990) - 0xdev
- remove external proposals now that outside edits go live - (42c81e6) - 0xdev
- run cargo-vet's lockfile audit from its own script - (c7deff9) - 0xdev
- reuse pinned builds through one script for every executable - (a39ba65) - 0xdev
#### Miscellaneous Chores
- (**deps**) pin the cargo-vet build with libz-sys 1.1.33 - (9e58302) - 0xdev
- (**deps**) accept unmaintained chrono (RUSTSEC-2026-0543) - (db52505) - 0xdev
- merge the WASM freshness check that runs without cargo - (43c29f0) - 0xdev
- merge the WASM freshness check that runs without cargo - (9dd9ae7) - 0xdev
- merge the visual writing editor for blog posts - (37529a5) - 0xdev
- merge the post page limits for the signed-out dialog - (7316881) - 0xdev
- merge the file post's browser copy fix after a sign-out - (ffb3dcc) - 0xdev
- merge the move from chrono to jiff - (d3a346e) - 0xdev
- merge the unsafe-code fixes and the Tinymist build patch - (217fb27) - 0xdev
- name chrono's remaining users in its advisory ignore - (b106954) - 0xdev
- drop two imports Tinymist's build rejects on Rust 1.100 - (bfcc8ee) - 0xdev
- merge the clippy cleanup and the id_token exp overflow fix - (ecc97fc) - 0xdev
- merge the post page's signed-out dialog and its checks - (9533187) - 0xdev
- merge just test editor-browser and its tag pipeline step - (6cccb26) - 0xdev
- merge the fixes for timed-out vitest tests - (dc8db7c) - 0xdev
- merge the RustSec fixes for zip, libz-sys and chrono - (fc6b5bb) - 0xdev
- merge Divider on lines of its own - (e2646a3) - 0xdev
- drop lint settings that match clippy's defaults - (51e2fda) - 0xdev
- merge the busy state and drop notice for held input - (53f1bff) - 0xdev
- merge held input for the writing view - (d8ab768) - 0xdev
- merge the server check of the post page's user - (f59ec3d) - 0xdev
- merge the tag pipeline timing and RustSec fixes - (128ac47) - 0xdev
- merge main at 1.0.0-rc.27 - (07860ee) - 0xdev
- merge the editor save fixes - (281e2f0) - 0xdev
#### Style
- (**engine**) format six files that cargo fmt reported - (c5b8127) - 0xdev
- format the date module and its callers - (4186a33) - 0xdev
- format the two files rustfmt flags - (1dd951e) - 0xdev

- - -
## 1.0.0-rc.27 - 2026-11-12
#### Features
- (**build**) bundle a theme's local CSS imports - (f1cd4b9) - 0xdev
- (**builder**) let a theme split its structural skin into files - (7c03fcd) - 0xdev
- (**css**) declare the shell objects in the CSS standard - (3b516e8) - 0xdev
- (**css**) add the CSS standard registry - (6af4850) - 0xdev
- (**engine**) validate SVG in the confined worker - (11a3323) - 0xdev
- (**scripts**) run the sakka-db PostgreSQL tests with `just test postgres` - (e6eed3f) - 0xdev
- (**themes**) move index pages onto the CSS standard - (0ae5396) - 0xdev
- (**themes**) move content components onto the CSS standard - (49a6b69) - 0xdev
- (**themes**) move posts, prose and the table of contents onto the CSS standard - (1af2b1d) - 0xdev
- (**themes**) move the hero, carousel and masthead onto the CSS standard - (e0055e9) - 0xdev
- (**themes**) let the card addon slot style post cards and section items - (f209026) - 0xdev
- (**themes**) move cards and card lists onto the CSS standard - (b6ee574) - 0xdev
- (**themes**) move the page shell onto the CSS standard - (d5dbfb8) - 0xdev
- (**themes**) fix the stylesheet order with cascade layers - (5ee8dbc) - 0xdev
- (**web**) share source history through CodeMirror and Vim - (69f8b48) - 0xdev
- (**web**) project Typst into guarded visual edits - (3b8475a) - 0xdev
- (**web**) preserve Typst source through parser validation - (4e7fa02) - 0xdev
- coordinate source mutations with durable SQL recovery - (1b274a3) - 0xdev
- own filesystem recovery beyond SQL lock lifetime - (1b52759) - 0xdev
- journal reversible filesystem mutations - (a689f79) - 0xdev
- record filesystem mutation commit outcomes - (cb69420) - 0xdev
- add managed Typst writing and captured post publication - (e381519) - 0xdev
- preserve source envelopes and captured table snapshots - (6b1368e) - 0xdev
- compile captured CSV through bounded virtual inputs - (3deed93) - 0xdev
#### Bug Fixes
- (**api**) recheck the credential in managed authoring writes - (6c5a401) - 0xdev
- (**backend**) send the session cookie from the OIDC exchange - (1e1151f) - 0xdev
- (**build**) keep @font-face rules that come from imported files - (577845d) - 0xdev
- (**build**) keep bundled theme CSS inside the theme folder - (3115523) - 0xdev
- (**builder**) finish appended stylesheet writes before returning - (218f19f) - 0xdev
- (**cli**) print warnings from commands without a subscriber - (370bfa3) - 0xdev
- (**css**) keep rules after <!-- and --> when wrapping them in a layer - (daf80d3) - 0xdev
- (**css**) read layer names past comments in an @layer rule - (53130f0) - 0xdev
- (**css**) rebase URLs of imported files and cap a bundle's size - (7e93d2c) - 0xdev
- (**css**) tighten legacy class and state validation in the standard - (621b617) - 0xdev
- (**db**) bound terminal jobs for every creator - (82c48c1) - 0xdev
- (**db**) read space and category files off the runtime at startup - (0805f7e) - 0xdev
- (**db**) read the legacy media manifest off the runtime at startup - (ed19e1b) - 0xdev
- (**db**) give each SQLite database its own write queue - (c90ab9d) - 0xdev
- (**db**) walk contributor history off the runtime in the sync - (2712cc0) - 0xdev
- (**db**) walk and read post sources off the runtime in the sync - (f17a670) - 0xdev
- (**db**) read capability revocations as a Boolean on PostgreSQL - (168ba08) - 0xdev
- (**db**) read revoked media capabilities on PostgreSQL - (c8ecec8) - 0xdev
- (**db**) lock the space before the post in managed writes - (476c80c) - 0xdev
- (**db**) answer publication status through the shared space grant - (1331f4b) - 0xdev
- (**db**) lock the space before the permission in space_grant - (56655ca) - 0xdev
- (**db**) close public output when a managed post leaves public reach - (6300657) - 0xdev
- (**db**) hide private spaces from managed writers without a grant - (6592f45) - 0xdev
- (**deps**) update rustix to 1.1.6 for RUSTSEC-2026-0486 - (a311100) - 0xdev
- (**deps**) override glob and minimatch for two moderate advisories - (df738e1) - 0xdev
- (**deps**) update libz-sys to 1.1.31 for RUSTSEC-2026-0418 - (02cfc65) - 0xdev
- (**engine**) escape theme colours in social cards - (f2a51b8) - 0xdev
- (**engine**) check uploaded SVG in the confined worker - (3d8964c) - 0xdev
- (**engine**) report a worker past its CPU limit as a resource limit - (db42b6e) - 0xdev
- (**engine**) limit how deep SVG elements may nest - (d167869) - 0xdev
- (**engine**) limit what a stylesheet can cost the parser - (0cd8909) - 0xdev
- (**engine**) change how the vendored parser adds calc() sums - (890aca2) - 0xdev
- (**engine**) check post mirror heads off the runtime worker - (68bcbc0) - 0xdev
- (**engine**) read the restored Git version off the runtime worker - (3f311f8) - 0xdev
- (**engine**) configure and push the Git remote off the runtime worker - (7376a76) - 0xdev
- (**engine**) read Git history and versions off the runtime worker - (2e460b6) - 0xdev
- (**engine**) finish component style appends before the next build step - (871df37) - 0xdev
- (**engine**) read the layout theme manifest off the runtime worker - (30151f7) - 0xdev
- (**engine**) read component manifest defaults off the runtime worker - (a540cc6) - 0xdev
- (**engine**) read addons and theme manifests off the runtime worker - (47775a0) - 0xdev
- (**engine**) read theme structure manifests off the runtime in handlers - (82e4e9c) - 0xdev
- (**engine**) read theme tokens off the runtime worker - (2d294d7) - 0xdev
- (**engine**) read theme catalogs and previews off the runtime worker - (a04f9c9) - 0xdev
- (**engine**) type built pages off the runtime worker when injecting - (05e0b06) - 0xdev
- (**engine**) list built theme styles off the runtime worker - (8cc379f) - 0xdev
- (**engine**) read appearance manifest defaults off the runtime worker - (4f54e75) - 0xdev
- (**engine**) read component manifests off the runtime worker - (68a79a1) - 0xdev
- (**engine**) read theme structure manifests off the runtime worker - (599d151) - 0xdev
- (**engine**) resolve space themes off the runtime worker in builds - (aa3c7d8) - 0xdev
- (**engine**) read the active generation off the runtime worker - (8bbc865) - 0xdev
- (**engine**) load and save the site config off the runtime worker - (937a66e) - 0xdev
- (**engine**) component list no longer returns a description - (59f92d2) - 0xdev
- (**engine**) API errors give a plain message and a next step - (7cbf874) - 0xdev
- (**engine**) keep source renames from stopping the watcher - (ea00e97) - 0xdev
- (**engine**) block one refused schedule instead of the whole tick - (056668e) - 0xdev
- (**engine**) keep one managed file from stopping every sync - (256a30e) - 0xdev
- (**engine**) keep one bad post location out of the whole build - (8a7b3aa) - 0xdev
- (**engine**) list themes off the runtime worker in settings - (c129cca) - 0xdev
- (**engine**) read auth page theme tokens off the runtime worker - (aee147d) - 0xdev
- (**engine**) read adopted legacy sources off the runtime worker - (e694998) - 0xdev
- (**engine**) handle theme fonts and archives off the runtime worker - (d3fbb08) - 0xdev
- (**engine**) copy themes and scan spaces off the runtime worker - (6a927ef) - 0xdev
- (**engine**) handle theme style and file writes off the runtime worker - (3cf3e35) - 0xdev
- (**engine**) create space directories off the runtime worker - (47eb5e7) - 0xdev
- (**engine**) back up and write restored sources off the runtime worker - (8c953ff) - 0xdev
- (**engine**) handle category files off the runtime worker - (ce5d067) - 0xdev
- (**engine**) handle Trash files off the runtime worker - (45b44e4) - 0xdev
- (**engine**) write post sources off the runtime worker - (4dc8dc9) - 0xdev
- (**engine**) read page editor theme manifests off the runtime worker - (92a131c) - 0xdev
- (**engine**) read post sources off the runtime worker - (a8c36a7) - 0xdev
- (**engine**) read and write bundle files off the runtime worker - (17daf9c) - 0xdev
- (**engine**) handle library module files off the runtime worker - (e3e7d85) - 0xdev
- (**engine**) let the crawler check page run its script - (69c0e95) - 0xdev
- (**engine**) leave the module path out of CLI warnings - (020ab7c) - 0xdev
- (**engine**) await theme file reads off the runtime worker - (33ed62b) - 0xdev
- (**engine**) keep the crawler trap URL at /_sakka/crawler-trap - (dcfa3b0) - 0xdev
- (**engine**) compile posts again after an engine upgrade - (7bc9e15) - 0xdev
- (**engine**) retain operator authority for appearance - (3474b0d) - 0xdev
- (**engine**) retain admin authority for bundle freeze - (6b86ff7) - 0xdev
- (**engine**) retain operator authority for layout writes - (d8a98c1) - 0xdev
- (**engine**) retain operator authority for library writes - (96389db) - 0xdev
- (**engine**) retain operator authority for media backends - (774fe23) - 0xdev
- (**engine**) retain operator authority for component config - (a951ac8) - 0xdev
- (**engine**) retain operator authority for home sections - (7dd1dbf) - 0xdev
- (**engine**) retain authority for portal configuration - (3194d91) - 0xdev
- (**engine**) retain authority for theme config writes - (a650b1b) - 0xdev
- (**engine**) retain authority for theme assignments - (4e71700) - 0xdev
- (**engine**) retain authority for customization policy writes - (34abe47) - 0xdev
- (**engine**) retain authority for invite ceiling writes - (0f7feba) - 0xdev
- (**engine**) reject Windows drive-relative slugs - (34b5668) - 0xdev
- (**engine**) bind OIDC UserInfo subject to ID token - (239d159) - 0xdev
- (**engine**) recheck operator authority for theme files - (a2e6d38) - 0xdev
- (**engine**) deny new OIDC sign-in when registration is closed - (292e8f6) - 0xdev
- (**engine**) enroll OIDC identities under registration policy - (800c38a) - 0xdev
- (**engine**) preserve publication lock order for space writes - (bdd77a4) - 0xdev
- (**engine**) recheck legacy space updates at save - (4fca275) - 0xdev
- (**engine**) recheck space settings authority at save - (ab2fcb4) - 0xdev
- (**engine**) guard space settings writes in transactions - (c160f7a) - 0xdev
- (**engine**) recheck authority for settings import - (12b737c) - 0xdev
- (**engine**) guard instance settings writes with current admin - (51c918f) - 0xdev
- (**engine**) guard administrator setting transactions - (e35e9f3) - 0xdev
- (**engine**) recheck invitation authority at grant commit - (b7396a7) - 0xdev
- (**engine**) recheck space authority before member grants - (964b95f) - 0xdev
- (**engine**) serialize space permission grants with revocation - (2f84c06) - 0xdev
- (**engine**) close stale token grants after role changes - (f4219a0) - 0xdev
- (**engine**) gate public output on private Git restore - (25c7d0d) - 0xdev
- (**engine**) gate public output on space page deletion - (8bfdc84) - 0xdev
- (**engine**) fail closed on OIDC and passkey policy errors - (bf6788a) - 0xdev
- (**engine**) close public output on content removal - (85e591d) - 0xdev
- (**engine**) harden production security boundaries - (fe43282) - 0xdev
- (**media**) read local media files off the runtime worker - (7ea26fe) - 0xdev
- (**sakka-css**) count nesting on the parser's own tokens - (ebec0e8) - 0xdev
- (**sakka-css**) keep deep parentheses away from the parser - (8ac37f9) - 0xdev
- (**sakka-css**) keep CSS nested too deep away from the parser - (54884f1) - 0xdev
- (**sakka-css**) refuse imports nested more than 16 levels deep - (5e3c4ea) - 0xdev
- (**sakka-css**) reject a class both renamed and legacy - (48691e1) - 0xdev
- (**theme**) read imports with a comment in the statement - (267f3bd) - 0xdev
- (**theme**) keep anonymous layers below tokens and settings - (b088065) - 0xdev
- (**theme**) strip a byte order mark from theme and custom CSS - (e39a80e) - 0xdev
- (**theme**) start each published stylesheet with the layer order - (767c1df) - 0xdev
- (**theme**) keep once-linked sheets for a child with its own stylesheet - (df8d2fc) - 0xdev
- (**theme**) rank unlayered imports with the theme - (00ad743) - 0xdev
- (**themes**) ignore preview messages from other windows - (1883d70) - 0xdev
- (**themes**) name an invalid manifest in the style write refusal - (de7f39f) - 0xdev
- (**themes**) read social card colours from the published stylesheet - (2f6d3dd) - 0xdev
- (**themes**) delete style blocks from the files the editor writes - (b702066) - 0xdev
- (**themes**) refuse a style write when the inherited rules are unknown - (7fdf0a6) - 0xdev
- (**themes**) take social card colours from the theme's tokens - (ab31f59) - 0xdev
- (**themes**) read style blocks from the files the editor writes - (594d249) - 0xdev
- (**themes**) keep inherited styles when a child theme is edited - (979339d) - 0xdev
- (**themes**) keep --surface working on the hero and home header - (8109f2d) - 0xdev
- (**themes**) let saved section text styles reach page prose - (6cea5be) - 0xdev
- (**themes**) tighten the legacy list and the directory count hook - (fff2fd3) - 0xdev
- (**themes**) hide compare labels under both names - (71446b8) - 0xdev
- (**themes**) keep figure frames whole on dark and child themes - (e8144df) - 0xdev
- (**themes**) mark a revealed redacted span with aria-pressed - (2f3146b) - 0xdev
- (**themes**) keep the dark label look on block spoilers only - (47aac3f) - 0xdev
- (**themes**) apply the figure style setting on the site - (6bbbba5) - 0xdev
- (**themes**) mark text blocks as prose, not the whole page content - (83501af) - 0xdev
- (**themes**) let page prose inherit its text size again - (5aa8162) - 0xdev
- (**themes**) make the hero scroll cue scroll past the hero - (a2d525b) - 0xdev
- (**themes**) give the hero scroll cue its target - (8e12ca5) - 0xdev
- (**themes**) put the card face on the card root - (160e5c9) - 0xdev
- (**themes**) give each card part one meaning on every card kind - (13a0ca5) - 0xdev
- (**themes**) emit section variants only for real section styles - (428d591) - 0xdev
- (**themes**) make the directory search and goo card highlight find their cards - (32939ac) - 0xdev
- (**themes**) keep the legacy shell names working beside the standard ones - (2bad9e2) - 0xdev
- (**themes**) drop the footer-links class from the footer link wrapper - (6b9a585) - 0xdev
- (**themes**) give a sticky header a fallback background - (13db3b7) - 0xdev
- (**themes**) keep the page builder's styles directly in the theme layer - (05e32cf) - 0xdev
- (**themes**) let theme skins beat the base theme's rules again - (6b027b7) - 0xdev
- (**themes**) leave the sticky header's background to the theme - (95cdaa7) - 0xdev
- (**themes**) put a copied theme's loose rules in the theme layer - (b5c486f) - 0xdev
- (**themes**) put theme stylesheets without layers in the theme layer - (21c8b73) - 0xdev
- (**themes**) keep saved theme edits above the generated settings - (daa0d8c) - 0xdev
- (**themes**) apply reader settings and dark card shadows - (81bbb2b) - 0xdev
- (**themes**) edit card and section blocks in the file that holds them - (4655cc1) - 0xdev
- (**themes**) read the unbundled style.css fallback inside the theme - (23c052f) - 0xdev
- (**web**) call the theme page's override panel what it counts - (e881097) - 0xdev
- (**web**) remove the post editor's Move button - (6f5f612) - 0xdev
- (**web**) name each role the same way everywhere - (189213b) - 0xdev
- (**web**) stop printing the same count twice - (6e76b0d) - 0xdev
- (**web**) give count labels a singular form - (b90fddd) - 0xdev
- (**web**) describe the Editor role on the space permissions page - (a12bacd) - 0xdev
- (**web**) error messages say what failed and what to do next - (ae800b4) - 0xdev
- (**web**) plain wording in shared search, license and preview controls - (c90d775) - 0xdev
- (**web**) plain wording for users, invitations, profile and sign-in - (8acd8a8) - 0xdev
- (**web**) plain wording on pages, portal, layout, snippets and add-ons - (d698a48) - 0xdev
- (**web**) plain wording in the space pages and admin shell - (fd2997e) - 0xdev
- (**web**) plain wording on the Media and Encoding pages - (1bebb31) - 0xdev
- (**web**) plain wording in the post editor and editor preferences - (34a8ad8) - 0xdev
- (**web**) name networks the same way in all security text - (990b255) - 0xdev
- (**web**) sentence case for trash and dashboard post labels - (9d54247) - 0xdev
- (**web**) plain wording in bot protection, firewall and logs - (8c6d8d5) - 0xdev
- (**web**) plain wording on the Settings pages - (35d4529) - 0xdev
- (**web**) plain wording in card and section editors - (f6bc5d2) - 0xdev
- (**web**) remove option descriptions from component editors - (afe928b) - 0xdev
- (**web**) plain wording in the theme editor - (0d3a75b) - 0xdev
- (**web**) plain wording on the Themes pages - (2b7a0b9) - 0xdev
- fence worker claims and preserve publication authority - (a4cf132) - 0xdev
- bound stylesheet parsing and confine SVG validation - (c8e6078) - 0xdev
- use shared grants for publication status - (2830328) - 0xdev
- keep recovery artifacts out of Git staging and history - (996ff12) - 0xdev
- wait for admitted credentials during session deletion - (33f17a5) - 0xdev
- observe category sources one at a time - (14bdc5d) - 0xdev
- recheck authority before deleting theme fonts - (0689b71) - 0xdev
- retain mutation ownership after request cancellation - (050309a) - 0xdev
- read post sources lazily during filesystem sync - (1561c55) - 0xdev
- close post access and worker resource exploits - (a009e97) - 0xdev
- enforce baitai job authority and resource bounds - (845d115) - 0xdev
- recheck authority for media mutations - (e323339) - 0xdev
- retain author authority through draft-share removal - (13096f0) - 0xdev
- retain authority through private-post revocation - (2e20aeb) - 0xdev
- retain invitation revoke authority through deletion - (827fdf5) - 0xdev
- bind addon removal to current operator - (7a0fbab) - 0xdev
- retain space authority through page deletion - (651ccda) - 0xdev
- keep operator authority through page deletion - (a343478) - 0xdev
- bind passkey deletion to current credential - (11b589a) - 0xdev
- recheck authority on remix deletion - (976b26d) - 0xdev
- recheck operator authority on remote delete - (c98a98d) - 0xdev
- recheck authority when deleting accounts - (8b87d45) - 0xdev
- hold current authority through TOTP removal - (f56172b) - 0xdev
- recheck authority when deleting encoding presets - (2af547a) - 0xdev
- hide internal media files from public reads - (5ee212c) - 0xdev
- recheck admin authority before encoding retry - (b2bba2f) - 0xdev
- recheck admin authority before encoding cancellation - (bec3874) - 0xdev
- serialize firewall rule removal with admin revocation - (bb04f65) - 0xdev
- recheck admin authority for firewall writes - (7f7a18d) - 0xdev
- recheck authority during invitation updates - (9b89413) - 0xdev
- recheck administrator authority for role changes - (66dccf0) - 0xdev
- recheck authority for private-post access grants - (02b04e9) - 0xdev
- recheck authority before minting private share links - (d5ee7a7) - 0xdev
- recheck authority for remix writes - (798d2fa) - 0xdev
- reject revoked credentials during profile updates - (d52f94d) - 0xdev
- recheck supporting-Page publication authority - (a5f52a2) - 0xdev
- recheck supporting-Page create authority - (006edf5) - 0xdev
- recheck supporting-Page save authority - (c2a31a3) - 0xdev
- recheck Portal publication authority at admission - (4409939) - 0xdev
- recheck Portal save authority at persistence - (21f8037) - 0xdev
- hold space authority through navigation publication - (f0453f5) - 0xdev
- hold space authority through navigation saves - (3993a21) - 0xdev
- enforce submit-key queue ceiling in write transaction - (fce6573) - 0xdev
- recheck baitai submit keys at job acceptance - (ec59a0e) - 0xdev
- verify admin authority when queuing Blender renders - (cb6b2af) - 0xdev
- verify admin authority when queuing manual encoding - (042acc8) - 0xdev
- recheck encoding config authority at write time - (a9b888c) - 0xdev
- guard addon placement with current operator authority - (cb75708) - 0xdev
- recheck operator authority for theme style deletion - (a1999eb) - 0xdev
- recheck operator authority before theme deletion - (b1b0cb5) - 0xdev
- guard theme import with current operator authority - (f2b41c1) - 0xdev
- recheck operator authority for theme writes - (cece782) - 0xdev
- hold operator authority through theme creation - (6dcfbc7) - 0xdev
- recheck operator authority for sidebar writes - (c16ca81) - 0xdev
- recheck operator authority for page editing - (92aa193) - 0xdev
- recheck operator authority for page writes - (17a5cd0) - 0xdev
- recheck writer authority before Git restore - (4fb7476) - 0xdev
- recheck operator authority for Git remote writes - (d3819f2) - 0xdev
- recheck operator authority for Git configuration - (959ba23) - 0xdev
- recheck admin authority for Trash mutations - (d386d41) - 0xdev
- recheck writer authority for post trash - (5f6eab5) - 0xdev
- recheck writer authority for post moves - (53fa840) - 0xdev
- recheck writer authority for category deletion - (70bfd20) - 0xdev
- check both spaces for content relocations - (f52da13) - 0xdev
- recheck writer authority for category updates - (5256af8) - 0xdev
- read category rows under content-write transaction - (9cff6a0) - 0xdev
- recheck admin credential when creating spaces - (39d07df) - 0xdev
- make space creation atomic under admin authority - (638275c) - 0xdev
- enforce shared anonymous auth quota - (a9dd2fd) - 0xdev
- share anonymous auth quota state across servers - (21988a5) - 0xdev
- recheck content-write authority at mutation time - (ac073d2) - 0xdev
- authorize media uploads at filename claim - (a6ee21a) - 0xdev
- recheck draft-share authority at grant time - (f3a8d76) - 0xdev
- block TOTP enrollment after credential revocation - (48c5f81) - 0xdev
- require a live credential for TOTP enrollment - (a71a9b9) - 0xdev
- block passkey enrollment after credential revocation - (04db22d) - 0xdev
- require a live credential for passkey enrollment - (a8ed8f4) - 0xdev
- recheck passkey and network policy before sessions - (ebe81ba) - 0xdev
- add transactional passkey session admission - (a2d129d) - 0xdev
- recheck network policy before OIDC sessions - (e3e5f7b) - 0xdev
- recheck network policy before TOTP sessions - (722c5d5) - 0xdev
- recheck network policy before password sessions - (3177f1b) - 0xdev
- recheck network policy during OIDC provisioning - (950329b) - 0xdev
- recheck network policy when redeeming invitations - (d7e92da) - 0xdev
- serialize registration with network policy updates - (64d8396) - 0xdev
- reuse verified binaries for release image assembly - (7daa00e) - 0xdev
#### Performance Improvements
- (**web**) count recovery and source bytes with fewer passes - (04beef5) - 0xdev
- (**web**) count table literal bytes without encoding each character - (f7e4390) - 0xdev
#### Documentation
- (**css**) correct what two comments say the nesting check does - (8ccaee2) - 0xdev
- (**css**) say where a theme's own layers rank - (32d221f) - 0xdev
- (**css**) publish the CSS standard and check pages against it - (ca08b58) - 0xdev
- (**sakka-css**) say what the goo card and hero strip look like - (6ad45be) - 0xdev
- (**sakka-css**) plain wording in the CSS standard - (783e779) - 0xdev
- (**sakka-css**) describe what the card object covers - (4d2da91) - 0xdev
- (**sakka-css**) say page section in four legacy reasons - (ecc3971) - 0xdev
- (**themes**) correct the spoiler and figure descriptions - (277ad49) - 0xdev
- correct three comments on theme CSS and the object list - (e37ed38) - 0xdev
- correct three comments on theme CSS - (a8918ad) - 0xdev
- link the CSS standard from the README - (ea9d072) - 0xdev
#### Tests
- (**api**) start the home sections rollback test from a stored value - (6107f74) - 0xdev
- (**api**) stop a removal retry test racing the build worker - (099ba02) - 0xdev
- (**builder**) move the stylesheet order tests to their own file - (e0336c1) - 0xdev
- (**builder**) give the no-base-theme case a sheet to refuse - (6b0a8a3) - 0xdev
- (**css**) measure merge copies in bytes allocated, not seconds - (dd897ad) - 0xdev
- (**css**) stop compiling if lightningcss and cssparser versions part - (57e28ca) - 0xdev
- (**db**) create fixture sweep schemas already dated and held - (29fedd0) - 0xdev
- (**db**) drop PostgreSQL fixture schemas that tests left behind - (6fabe9c) - 0xdev
- (**db**) cover a content database restart on both backends - (b073b88) - 0xdev
- (**db**) assert seeded timestamps survive the PostgreSQL upgrade - (0a4dab1) - 0xdev
- (**db**) run the date order restart backfill on PostgreSQL - (d9d774d) - 0xdev
- (**db**) run page draft and content reference tests on PostgreSQL - (297bdfc) - 0xdev
- (**db**) require a CHECK violation for legacy role inserts - (d45996a) - 0xdev
- (**db**) compare firewall history with its own latest migration - (92e4ce3) - 0xdev
- (**db**) leave post tags to the column default in the author test - (3764875) - 0xdev
- (**db**) create post share fixtures with portable SQL - (f0a1804) - 0xdev
- (**db**) leave post tags to the column default in the upgrade test - (b7a4db1) - 0xdev
- (**db**) compare migration histories with their sources - (b7c83d5) - 0xdev
- (**db**) leave post tags to the column default in the authority test - (f5c84f4) - 0xdev
- (**db**) create the post_shares fixture space on PostgreSQL - (b02d8d1) - 0xdev
- (**db**) pin the answers of every managed post write - (cc3e91b) - 0xdev
- (**db**) present a credential in the PostgreSQL connection test - (86541d5) - 0xdev
- (**e2e**) let a cleanup pass over a space that was never seeded - (5c33adf) - 0xdev
- (**e2e**) compare skin twins by full style and by elements - (c09339d) - 0xdev
- (**engine**) give theme import 5 s before calling it blocked - (879f3ba) - 0xdev
- (**engine**) compare inherited xattr names in any order - (744c783) - 0xdev
- (**engine**) make the long file name test reach the name check - (8e04c1e) - 0xdev
- (**engine**) check the warning sakka build prints for a missing import - (e336bfa) - 0xdev
- (**engine**) run crawler tests on PostgreSQL - (dc87d6e) - 0xdev
- (**engine**) stop candidate tests expiring with the calendar - (6767ad4) - 0xdev
- (**engine**) seed spaces for grant authority HTTP tests - (08c273a) - 0xdev
- (**firewall**) let a held delete wait its turn in the write queue - (99ae78a) - 0xdev
- (**themes**) reuse the directory search space on a second run - (413c67b) - 0xdev
- (**themes**) measure the post body without what follows it - (ef461e7) - 0xdev
- (**themes**) tighten the child theme stylesheet tests - (1ac8426) - 0xdev
- (**themes**) make the skin loader's order test catch an unsorted read - (15e6bf3) - 0xdev
- (**themes**) cover compare video playback in the script tests - (29177c6) - 0xdev
- (**themes**) pin the figure style names, rules and layer - (28d870c) - 0xdev
- (**themes**) follow the post title selector in the layer test - (52dee46) - 0xdev
- (**themes**) pin legacy post classes and tidy the prose registry - (1223fc5) - 0xdev
- (**themes**) drop a no-op replace from the hero scroll target test - (078ba0b) - 0xdev
- (**themes**) pin the current dot and hero variants, tidy the carousel - (de60cb8) - 0xdev
- (**themes**) cover the goo highlight on standard-only card markup - (aa19fc9) - 0xdev
- (**themes**) cover the logo-right header and the legacy part classes - (b37d60b) - 0xdev
- (**themes**) record the built-in themes' computed styles - (e60d2f7) - 0xdev
- (**web**) reject a table snapshot one byte over its 1 MiB limit - (4bfe813) - 0xdev
- (**web**) remove the child themes the stylesheet spec creates - (73842ec) - 0xdev
- (**web**) match the reworded queue chips, search paths and empty state - (f0c1e2f) - 0xdev
- (**web**) match the encoder queue detail text - (b30e663) - 0xdev
- (**web**) seed portal spaces so a second run of the hooks works - (5795716) - 0xdev
- (**web**) state what the shell parts check leaves out - (f545d88) - 0xdev
- run CLI build tests in the one-worker pass - (8307171) - 0xdev
- verify complete PostgreSQL migration histories - (a7449f4) - 0xdev
- keep LSP probe startup outside the fault CPU budget - (8fc7bf8) - 0xdev
- isolate credential race barriers per runtime - (5a9b512) - 0xdev
- stop waiting when a held-file request ends without opening it - (c2ce758) - 0xdev
- serve later reads of a held file from a regular file - (bb66f48) - 0xdev
- restore the appearance settings after each test - (81ac7de) - 0xdev
- run trigger-based rollback tests on PostgreSQL - (1210c25) - 0xdev
- inject write failures through the shared trigger helper - (eb9c855) - 0xdev
- open concurrent test databases through test support - (b74e82b) - 0xdev
- capture Page and sidebar publications as an operator - (359bf99) - 0xdev
- save space drafts through SpaceWrite - (df5f61f) - 0xdev
- capture space publications through SpaceWrite - (97ce4cc) - 0xdev
- pin the snapshot actor check and global token answers - (d9b6747) - 0xdev
- exercise Sakka through the shared production boundary - (4de7657) - 0xdev
- run managed store fixtures through real sessions - (c4d7d06) - 0xdev
- keep process startup from tripping the LSP CPU budget - (92f4301) - 0xdev
- capture reusable web security boundaries - (24f7750) - 0xdev
#### Build system
- (**ci**) run the database and engine tests on PostgreSQL - (e4d9823) - 0xdev
- (**ci**) classify the editor syntax build in local release checks - (0af8cf3) - 0xdev
- refuse Codeberg pushes of unchecked work - (f35d973) - 0xdev
- add a PostgreSQL scope to the test runner - (c63eabb) - 0xdev
#### Continuous Integration
- retry Cargo's network fetches for about three minutes - (8857409) - 0xdev
- run tag checks and binary builds side by side - (381eea9) - 0xdev
- run the engine tests when the standard export changes - (1d33303) - 0xdev
- run the sakka-db tests against PostgreSQL - (f440129) - 0xdev
#### Refactoring
- (**builder**) name the base theme in one constant - (67da129) - 0xdev
- (**builder**) log an unbundled stylesheet through tracing - (c856fe0) - 0xdev
- (**css**) leave empty sections out of the standard's documentation - (206b864) - 0xdev
- (**db**) extract baitai lifecycle tests - (6aac0b2) - 0xdev
- (**db**) run startup data upgrades from one function - (d868048) - 0xdev
- (**db**) remove actor-less space draft writes and page captures - (422df4c) - 0xdev
- (**db**) remove actor-less space publication captures - (0acc38f) - 0xdev
- (**db**) name the file watcher on observe_external_rename - (5fe288d) - 0xdev
- (**db**) remove retire_public_post from the public API - (2dc496f) - 0xdev
- (**db**) share admission checks and correct GrantActor docs - (4cb14f3) - 0xdev
- (**db**) take presented credentials on managed writes - (fe7222c) - 0xdev
- (**db**) read space grants through one function - (838b93e) - 0xdev
- (**db**) let managed writes recheck a presented credential - (24979ff) - 0xdev
- (**db**) move firewall tests into child module - (0fd7a50) - 0xdev
- (**engine**) separate the worker transport from compile results - (162aebe) - 0xdev
- (**engine**) move SVG validation to sakka-content - (618b485) - 0xdev
- (**engine**) read crawler observation settings in Sakka - (b7bfce5) - 0xdev
- (**engine**) split settings tests and instance apply logic - (dc3a202) - 0xdev
- (**engine**) split space invitation tests by topic - (0a72f4f) - 0xdev
- (**sakka-css**) list renamed classes as a table - (1c4b25f) - 0xdev
- (**sakka-css**) move the legacy class list to its own file - (ff9ae60) - 0xdev
- (**themes**) move the child theme style tests to their own file - (ee1e319) - 0xdev
- (**themes**) split the codex and terminal skins by topic - (3cd4328) - 0xdev
- (**themes**) move the built-in skins onto the CSS standard - (1a00d2b) - 0xdev
- (**themes**) split vanilla-base style.css by topic - (23ff4e3) - 0xdev
- require actors for publication and space writes - (4a908ff) - 0xdev
- retain auth tests for the pending login branch - (5c212a8) - 0xdev
- extract registration and invitation tests - (1cbef18) - 0xdev
- extract coalescing Git commit queue - (75dc1c1) - 0xdev
- extract theme filesystem helpers - (125e59d) - 0xdev
- use the kiban, mamori and banpei crates - (b8716eb) - 0xdev
- use shared optional request diagnostics - (35103ab) - 0xdev
- consume shared routes and server lifecycle - (92ad386) - 0xdev
- use shared credential and session infrastructure - (27d04e2) - 0xdev
- consume shared browser and proxy protection - (8318c61) - 0xdev
- split request boundary modules - (06486ac) - 0xdev
- move passkey handler tests into child module - (aec7e71) - 0xdev
- move session tests into child module - (a50ef4c) - 0xdev
- move OIDC provisioning into child module - (5efff3c) - 0xdev
- move registration handler into child module - (e61d3fb) - 0xdev
- extract legacy post directory indexing - (45c5444) - 0xdev
- move Typst compiler tests to child module - (1a07e9e) - 0xdev
#### Miscellaneous Chores
- (**deps**) accept RUSTSEC-2026-0459 until sqlx allows the fix - (14d8f67) - 0xdev
- (**deps**) vet the toml crates added with source envelopes - (85f24f1) - 0xdev
- (**engine**) vendor lightningcss 1.0.0-alpha.72 unchanged - (6ac8c49) - 0xdev
- (**engine**) enable env-filter only with the serve feature - (071b24d) - 0xdev
- (**themes**) drop a repeated footer selector in the codex skin - (2221566) - 0xdev
- (**themes**) drop CSS that no markup uses - (f54615a) - 0xdev
- merge PostgreSQL compatibility and runtime I/O fixes - (a1f938f) - 0xdev
- merge the count, role and Move button fixes - (d37dece) - 0xdev
- merge the plain wording cleanup - (91af016) - 0xdev
- merge main into the wording cleanup - (6b6abcc) - 0xdev
- merge the managed post failure isolation - (4d46af5) - 0xdev
- merge the visual writing editor - (cda1663) - 0xdev
- merge the CSS standard - (fd0cefe) - 0xdev
- merge main into feat/css-standard - (7d58fa3) - 0xdev
- regenerate API contracts for Mamori's documented types - (196dd24) - 0xdev
- record reviewed dependency delta audits - (c89d4b4) - 0xdev
- keep cache probes in test builds - (498731f) - 0xdev
- merge the visual writing editor branch - (03a0a9f) - 0xdev
#### Style
- (**builder**) format the theme stylesheet code - (b98fc85) - 0xdev
- (**builder**) write the font block separator as an escape - (2b181fa) - 0xdev
- rewrap a long comment line in the base theme's stylesheet - (272bfc2) - 0xdev
- format the Rust files changed on this branch - (9af1c7d) - 0xdev

- - -
## 1.0.0-rc.26 - 2026-10-27
#### Bug Fixes
- support the release image Python archive API - (db2de99) - 0xdev
- scope runner Git trust to the selected checkout - (c3b39be) - 0xdev
- require full local release checks before versioning - (4f7a3e9) - 0xdev
- align browser checks with hardened access - (1f1d792) - 0xdev
#### Tests
- assert the Node 22 SQLite warning in its fixture - (821c72e) - 0xdev

- - -
## 1.0.0-rc.25 - 2026-10-26
#### Tests
- (**web**) cover focus in the current user dialog - (aa2279f) - 0xdev

- - -
## 1.0.0-rc.24 - 2026-10-26
#### Bug Fixes
- check builds without server features before tagging - (f22385c) - 0xdev
#### Tests
- (**web**) assign operator authority to browser fixtures - (26e91ca) - 0xdev

- - -
## 1.0.0-rc.23 - 2026-10-26
#### Features
- (**engine**) serve exact-item investigation access - (75af82b) - 0xdev
- (**engine**) persist audited investigation grants - (603e80f) - 0xdev
- (**engine**) enforce explicit operator authority - (5616f3e) - 0xdev
- (**engine**) add locally assigned operator permissions - (52869e7) - 0xdev
- add audited private-content investigation interface - (834605a) - 0xdev
- disclose ended investigations to space administrators - (5d53f30) - 0xdev
- test Sakka access boundaries across personas - (ca80e9c) - 0xdev
- add loopback confidentiality probe - (7bd2721) - 0xdev
#### Bug Fixes
- (**api**) hide private Git contributor profiles - (e228129) - 0xdev
- (**api**) scope backlinks to their source space - (b1ff3db) - 0xdev
- (**db**) hide foreign unlisted destination posts - (9dc050c) - 0xdev
- (**engine**) require explicit authority over private spaces - (7247cbf) - 0xdev
- (**engine**) gate encoding queue by source access - (ea40ca0) - 0xdev
- (**engine**) limit media reference updates to writable spaces - (8f7c015) - 0xdev
- (**engine**) hide restricted posts from media usage - (b4a4820) - 0xdev
- (**engine**) gate private media in ZIP downloads - (1018e78) - 0xdev
- (**engine**) require destination access for media moves - (0b583d0) - 0xdev
- (**engine**) require source access for media moves - (d25e8d8) - 0xdev
- (**engine**) filter admin media listings by read access - (48b084d) - 0xdev
- (**engine**) gate private media before encoding and output reads - (1e97ad9) - 0xdev
- (**engine**) revoke worker access after owner demotion - (ddd36a7) - 0xdev
- (**engine**) require space access to delete scoped media - (324093c) - 0xdev
- (**engine**) scope theme previews to assigned spaces - (f63e2b2) - 0xdev
- (**engine**) close LSP sessions when space access is revoked - (6e8de90) - 0xdev
- (**engine**) recheck LSP ticket access on redemption - (7f87717) - 0xdev
- (**engine**) deny media reads when a space is missing - (603bb0a) - 0xdev
- (**engine**) require admin for home spaces preview - (876835f) - 0xdev
- (**engine**) restrict theme editor catalogs to admins - (7bcb3ca) - 0xdev
- (**engine**) protect layout and theme editor reads - (4df75fa) - 0xdev
- (**engine**) protect live component editor reads - (f408082) - 0xdev
- (**engine**) reject cross-origin session writes - (5e0152d) - 0xdev
- (**engine**) protect unpublished theme style source - (90a4f2f) - 0xdev
- (**engine**) protect admin editor and inventory reads - (565b9c5) - 0xdev
- (**engine**) protect editor configuration reads - (6b9a077) - 0xdev
- (**engine**) protect library module source - (198a98d) - 0xdev
- (**engine**) require admin for theme source reads - (cdae1b3) - 0xdev
- (**git**) bind owner history to post creation revision - (646e10d) - 0xdev
- (**git**) isolate post history by file incarnation - (ef1663c) - 0xdev
- close private audit and preview integration gaps - (242b11d) - 0xdev
- revoke canceled encoding job capabilities - (822d419) - 0xdev
- restrict Git history reads to post owners - (00ad633) - 0xdev
- close confidential reader disclosures - (7f18a13) - 0xdev
#### Tests
- (**engine**) count Windows journal records in a per-test folder - (5deb773) - 0xdev
- (**web**) distinguish operator fixtures from administrators - (1166f87) - 0xdev
#### Refactoring
- (**engine**) extract LSP authentication tests - (a325697) - 0xdev
- (**engine**) split HTTP permission tests by topic - (56f6cef) - 0xdev
- (**engine**) separate administration route policies - (cac54c9) - 0xdev
- (**engine**) separate encoding queue enrichment tests - (62c0ee1) - 0xdev
- (**engine**) extract encoding queue listing - (3f1a3c5) - 0xdev
- (**engine**) split media listing tests by topic - (f06bfe4) - 0xdev
- (**engine**) split Baitai render tests by topic - (727680b) - 0xdev
- (**engine**) split route policy manifest - (34f2bdd) - 0xdev
- (**engine**) split theme style RBAC tests - (316641c) - 0xdev
- (**git**) split history reads and tests into modules - (6b1a5fc) - 0xdev
- (**web**) extract user account API - (14fe5ae) - 0xdev
#### Miscellaneous Chores
- merge the per-test Windows journal folder - (7bd94b0) - 0xdev

- - -
## 1.0.0-rc.22 - 2026-10-24
#### Bug Fixes
- (**ci**) size the Tinymist build's free-space check to the build - (b412724) - 0xdev
- (**db**) move or remove a space's theme assignment with the space - (2c57911) - 0xdev
- (**db**) keep the homepage theme picked with Assign to homepage - (e8632fd) - 0xdev
- (**db**) pass the queued write transaction to sqlx in replace_theme - (d14c479) - 0xdev
- (**db**) move the default theme row into the site default setting - (22b1f1c) - 0xdev
- (**db**) queue media claim writes so no writer times out waiting - (414399a) - 0xdev
- (**db**) remove stored homepage theme assignments - (36679e3) - 0xdev
- (**db**) take the write lock up front when claiming media filenames - (690f93e) - 0xdev
- (**deps**) update tokio to 1.54.1 for RUSTSEC-2026-0386 - (c31c91e) - 0xdev
- (**deps**) update ctutils to 0.4.5 for RUSTSEC-2026-0385 - (3afb6b1) - 0xdev
- (**engine**) require an existing theme for a space theme setting - (befc413) - 0xdev
- (**engine**) refuse a settings import naming a missing theme - (ea6f05b) - 0xdev
- (**engine**) refuse theme settings that name a missing theme - (d5b8d22) - 0xdev
- (**engine**) require an existing theme and space for an assignment - (ad95bee) - 0xdev
- (**engine**) resolve a missing homepage or assigned theme to the default - (493d828) - 0xdev
- (**engine**) read the site default theme from its setting everywhere - (bde24dd) - 0xdev
- (**engine**) let the login and invitation theme assignments save - (ee62355) - 0xdev
- (**engine**) refuse to delete the site's default or homepage theme - (e3a2610) - 0xdev
- (**engine**) refuse homepage theme assignments - (3909bdf) - 0xdev
- (**engine**) build the exported settings file once - (6fb30d6) - 0xdev
- (**engine**) delete a theme's folder outside the database write lock - (dd429b8) - 0xdev
- (**engine**) escape stored values printed by the cards preview - (9234f9e) - 0xdev
- (**engine**) let quoted-string tokens hold brackets and quotes - (9ed7c1d) - 0xdev
- (**engine**) reject every control character in CSS values - (47f32c3) - 0xdev
- (**engine**) refuse to delete a theme that is assigned anywhere - (49a8271) - 0xdev
- (**engine**) build component settings into every theme's stylesheet - (293fde3) - 0xdev
- (**engine**) reject token values with unbalanced brackets or quotes - (8908009) - 0xdev
- (**engine**) cap the size of an imported theme settings file - (4f4995e) - 0xdev
- (**engine**) export and import only a theme's theme-wide settings - (d391023) - 0xdev
- (**engine**) remove a theme's stored settings when it is deleted - (fba56df) - 0xdev
- (**engine**) rebuild the site when component settings are saved - (e478ef5) - 0xdev
- (**engine**) build a new theme's stylesheet when it is created - (fdda56d) - 0xdev
- (**engine**) keep light colour overrides out of dark mode - (f5eefe2) - 0xdev
- (**engine**) apply theme dark tokens when the OS prefers dark - (f91dd41) - 0xdev
- (**media**) publish local files past the Windows path limit - (befa24e) - 0xdev
- (**web**) update happy-dom to 21.0.4 for GHSA-834v-8h66-3h79 - (c26bded) - 0xdev
- (**web**) let the gaps between theme card buttons open the theme - (80c72c1) - 0xdev
- (**web**) let the whole theme card open the theme again - (f312df7) - 0xdev
- (**web**) label the theme page assign button Assign theme - (f25d9ea) - 0xdev
- (**web**) stop nesting the Site default link in the theme card link - (46eec21) - 0xdev
- (**web**) keep theme editor edits made while a scope loads - (fcb72c2) - 0xdev
- (**web**) keep a scrolled-to control clear of the theme page edge - (c26223e) - 0xdev
- (**web**) show and use the site default theme from the settings - (d53b62d) - 0xdev
- (**web**) remove Homepage from the theme Assign dialog - (1f01e63) - 0xdev
- (**web**) keep an overridden value readable in the inheritance list - (c871847) - 0xdev
- (**web**) open another sidebar preview page at the top - (229c80c) - 0xdev
- (**web**) let the leave prompt answer the latest navigation - (e3e4be4) - 0xdev
- (**web**) free the theme gallery while a new theme builds - (1fc9258) - 0xdev
- (**web**) open a theme's copy even when its rebuild fails - (a8c9259) - 0xdev
- (**web**) copy the base theme's edits when a new theme is created - (1d491c7) - 0xdev
- (**web**) ask before the theme editor drops unsaved edits - (868d034) - 0xdev
- (**web**) hide theme editor panels a token theme can't save - (57b2309) - 0xdev
- (**web**) name the section band color field after what it sets - (f972f7a) - 0xdev
- (**web**) keep the button link error out of the URL field's name - (5d65fff) - 0xdev
- (**web**) flag a page button with a label but no link - (090a725) - 0xdev
- (**web**) check a section band color in its own field - (d8b2974) - 0xdev
- (**web**) ask before the block page editor drops unsaved edits - (a554de6) - 0xdev
- (**web**) ask before a block page mode switch drops its content - (419fcdb) - 0xdev
- (**web**) scroll a focused settings rail item into view on phones - (e6016cd) - 0xdev
- (**web**) let the strong focus ring keep a control's own offset - (1a97214) - 0xdev
- (**web**) keep focus rings inside the firewall pages and posts table - (5be5cba) - 0xdev
- (**web**) show keyboard focus on range sliders and the rules search - (7198f8c) - 0xdev
- (**web**) keep focus rings inside segmented controls and tab strips - (272a5b7) - 0xdev
- (**web**) show the focus ring on the dark rails and bars - (5be270e) - 0xdev
- (**web**) let the keyboard select a remix in the remix editor - (dbc7a9f) - 0xdev
- (**web**) show keyboard focus on admin buttons - (5c1dc42) - 0xdev
- (**web**) name the block page editor's icon buttons - (761012e) - 0xdev
- (**web**) name the block page editor's back link - (9f80dbe) - 0xdev
- (**web**) give the remix editor's controls 44px on phones - (2549fb0) - 0xdev
- (**web**) name the remix editor's delete buttons - (a69e018) - 0xdev
- (**web**) remove the e2e temp project when its server cannot exit - (d29f47a) - 0xdev
- (**web**) leave out the remix editor's panels until a remix exists - (290993b) - 0xdev
- (**web**) bound each e2e readiness request by the start timeout - (9c2b939) - 0xdev
- (**web**) skip e2e ports that a stuck server still holds - (0e9f570) - 0xdev
- (**web**) name the remix editor's back link - (78d8899) - 0xdev
- (**web**) put the remix editor's panels under the photo on phones - (c1b96dc) - 0xdev
- (**web**) give the remix editor's buttons their own row on phones - (071c527) - 0xdev
- (**web**) draw the missing icons on the Components page - (5e0bcc2) - 0xdev
- (**web**) give icon classes a display so inline icons draw - (7c901e4) - 0xdev
- set the site default theme in Settings, Appearance only - (2000abd) - 0xdev
- resolve the homepage theme only from the homepage setting - (f50d7ed) - 0xdev
- check decoration media names as media, not as CSS values - (d8adef7) - 0xdev
- stop offering the Buttons component settings for now - (e649c4b) - 0xdev
- start the new theme's rebuild without holding the request - (89a6570) - 0xdev
- keep the section page preview's scroll position across edits - (73156f1) - 0xdev
- give the Shape and Buttons editors controls and a preview - (47b0f40) - 0xdev
- remove the Cards Shape choice the server can't save - (0b8700f) - 0xdev
- keep a theme's edits when it is duplicated or exported - (d6231af) - 0xdev
#### Performance Improvements
- (**engine**) resolve the site and homepage themes with one query - (1a6ff40) - 0xdev
- (**engine**) load all component settings for the build in one query - (78d485f) - 0xdev
#### Documentation
- describe the token CSS's dark rules as they are now - (e4e1816) - 0xdev
#### Tests
- (**engine**) cover the edge cases of theme settings transfer - (718b302) - 0xdev
- (**web**) make the theme default checks hold up - (2b29382) - 0xdev
- (**web**) check the site default theme setting end to end - (86872ec) - 0xdev
- (**web**) check the homepage theme setting end to end - (06adfac) - 0xdev
- (**web**) bound the clicks of the scope-switch test - (b6c4892) - 0xdev
- (**web**) cover the theme editor's scope-switch prompt - (4a4f9d0) - 0xdev
- (**web**) cover the band color and button link field checks - (6df3d33) - 0xdev
- (**web**) cover the block page editor mode switch and leave guard - (4759549) - 0xdev
- (**web**) check the remaining e2e media cleanups - (9bfbf23) - 0xdev
- (**web**) measure editor and settings layouts after resize settles - (c3ea731) - 0xdev
- (**web**) retry media cleanup while upload variants hold the file - (131d17b) - 0xdev
- (**web**) check the remix editor's text colours in light and dark - (d5595c7) - 0xdev
#### Continuous Integration
- run the push checks in parallel - (6bb4af1) - 0xdev
- run the Rust steps only when a push changes Rust-side files - (3245597) - 0xdev
#### Refactoring
- (**db**) move the spaces tests into their own file - (2f78ed7) - 0xdev
- (**engine**) move the theme delete handler next to create - (023160f) - 0xdev
- (**engine**) move the theme API path tests into themes/tests.rs - (74a5754) - 0xdev
- (**engine**) move the theme transfer tests into transfer/tests.rs - (eb83490) - 0xdev
- (**engine**) move the token emitter tests into tokens/tests.rs - (427a101) - 0xdev
- (**web**) use resizeViewport in the editor breakpoint spec - (d704773) - 0xdev
- (**web**) drop focus rules that repeat the button default - (c292bd6) - 0xdev
- (**web**) translate the remix editor's messages and default label - (fb39e4a) - 0xdev
- (**web**) share the e2e test PNG and colour token probe - (bad64b2) - 0xdev
- (**web**) title the remix editor's cards from locale keys - (43251dd) - 0xdev
- (**web**) render settings section labels from locale keys - (1687cf6) - 0xdev
- (**web**) remove the unused atom labels and nav strings - (8d0b0ab) - 0xdev
- (**web**) render the shell's nav labels from locale keys - (bcd04d4) - 0xdev
- (**web**) keep stand-alone div icons block-level - (921d858) - 0xdev
- drop leftovers of the default theme assignment - (c5bb647) - 0xdev
- reuse RadioCardGroup for Shape and share the chrome values - (94cd11a) - 0xdev
#### Miscellaneous Chores
- (**web**) remove the unused nav.components locale string - (b781b61) - 0xdev
- merge the theme and page editor fixes - (636317f) - 0xdev
- merge main into the theme fixes branch - (3bfdd48) - 0xdev
- merge the media claim write queue - (4d935ed) - 0xdev
- merge the page editor fixes into the theme fixes branch - (7ba773b) - 0xdev
- merge the keyboard focus ring fixes - (64d7fc7) - 0xdev
- merge the media claim write-lock fix - (d92a596) - 0xdev
- merge the remaining e2e media cleanups and the Windows long-path fix - (f052d00) - 0xdev
- merge the e2e media cleanup and resize timing fixes - (d578d37) - 0xdev
- merge keyboard focus for admin buttons - (2c15db4) - 0xdev
- merge the remix editor's translated messages - (3bee647) - 0xdev
- merge the block page editor's control names - (3ad11ce) - 0xdev
- merge the remix editor phone fixes and shared e2e helpers - (935f29f) - 0xdev
- merge the e2e fixture fixes for servers that cannot exit - (e2403b1) - 0xdev
- merge the remix editor top bar branch - (c3b849a) - 0xdev
- merge the Components page icon fix - (8e8539e) - 0xdev
- merge the icon display fix - (0bac403) - 0xdev
- merge translatable shell nav and settings labels - (849052f) - 0xdev
#### Style
- (**engine**) format the theme settings import test - (4ea0a30) - 0xdev

- - -
## 1.0.0-rc.21 - 2026-10-22
#### Bug Fixes
- (**ci**) copy the Tinymist build patch into the image build - (ef577e0) - 0xdev
- (**deps**) update vitest to 4.1.12 - (9d5c21c) - 0xdev
- (**engine**) refuse addon placements for scopes no page renders - (b663829) - 0xdev
- (**engine**) refuse a blank space name on rename - (145117e) - 0xdev
- (**engine**) apply imported crawler observation settings at once - (9bd8aa0) - 0xdev
- (**engine**) keep the crawler policy when it cannot be reloaded - (e399eaf) - 0xdev
- (**engine**) apply saved crawler settings to the next request - (6198006) - 0xdev
- (**engine**) rebuild the public site after saving a setting it shows - (7f1a227) - 0xdev
- (**engine**) leave unlisted spaces out of the anonymous feed and tags - (a194b42) - 0xdev
- (**engine**) store space visibility as one of the three values - (958eb9e) - 0xdev
- (**engine**) refuse space visibility outside public, unlisted, private - (d365fe1) - 0xdev
- (**engine**) read space visibility as one typed value, failing closed - (8fc25c0) - 0xdev
- (**engine**) make indexed posts outside the three visibilities private - (d9ae84d) - 0xdev
- (**engine**) refuse post visibility outside public, unlisted, private - (9ae0cb8) - 0xdev
- (**engine**) read post visibility as one typed value, failing closed - (0b5fb3d) - 0xdev
- (**engine**) clamp the stored invite lifetime on the space-invite path - (87b68b4) - 0xdev
- (**engine**) check imported setting values the way PATCH does - (0a29776) - 0xdev
- (**engine**) clamp a stored invite lifetime when creating a site invite - (cb7b74a) - 0xdev
- (**engine**) restore old settings exports that list default_role - (c5aea78) - 0xdev
- (**engine**) count only listed posts on public space cards - (7b25041) - 0xdev
- (**engine**) list spaces in homepage previews as the site does - (9ceae9d) - 0xdev
- (**engine**) leave the new-post button out of editor previews - (4fe6d00) - 0xdev
- (**engine**) load interaction styles in style previews - (09ec103) - 0xdev
- (**engine**) let sandboxed previews load published theme fonts - (489ea9c) - 0xdev
- (**web**) let Override wait for a value before saving - (a1b248e) - 0xdev
- (**web**) leave the row's own key out of a refused value's message - (f8d893b) - 0xdev
- (**web**) stop the post editor from clearing visibility - (f07d60a) - 0xdev
- (**web**) show and choose Private visibility in the post editor - (d1b79b3) - 0xdev
- (**web**) ask before Lockdown or turning search indexing off - (882e607) - 0xdev
- (**web**) stop the Addons scope selector from being cleared - (2131597) - 0xdev
- (**web**) use the user settings endpoint in the new-post button - (64c8374) - 0xdev
- (**web**) show Scheduled for future-dated posts on the space Overview - (7951b96) - 0xdev
- (**web**) escape the hyphen in the space page path pattern - (13b14b2) - 0xdev
- (**web**) link spaces to /s/<slug> and redirect /spaces/<slug> - (88b57ef) - 0xdev
- (**web**) make the image remix editor readable in light mode - (41d6bdd) - 0xdev
- (**web**) colour the New Page dialog's labels with admin tokens - (09ad160) - 0xdev
- (**web**) open /admin/components in the default theme's workspace - (89e8fc6) - 0xdev
- (**web**) show the page editor's icon buttons on wide screens - (7a71aaf) - 0xdev
- (**web**) stack the page editor's link fields on narrow screens - (c6a3f6d) - 0xdev
- (**web**) count spaces on the default theme on the Themes screen - (c1eca26) - 0xdev
- (**web**) count scheduled posts apart from published on the dashboard - (7be27ef) - 0xdev
- (**web**) stack the Spaces list on narrow screens - (7678586) - 0xdev
- (**web**) mark private posts in the post lists - (68b3916) - 0xdev
- (**web**) keep the post Location column on one line - (bfb12f1) - 0xdev
- (**web**) keep long usernames inside the phone user cards - (183f2d8) - 0xdev
- (**web**) give phone search its own row when actions share the bar - (48081ba) - 0xdev
- (**web**) draw native controls in the admin colour scheme - (865c114) - 0xdev
- (**web**) give Badge colour variants a dark-mode style - (8ad5518) - 0xdev
- (**web**) outline the off switch in dark mode - (5b62b38) - 0xdev
- (**web**) give dark-mode text inputs a 3:1 border - (270bbcf) - 0xdev
- (**web**) tint dark-mode selections with the accent - (a4e9bac) - 0xdev
- (**web**) stop firewall automation labels printing over their values - (6f79fe7) - 0xdev
- (**web**) fit the firewall dashboard cockpit and layers on phones - (a4278c6) - 0xdev
- (**web**) scale the firewall chart to its axis, draw empty hours grey - (e8a8ca5) - 0xdev
- (**web**) wrap the firewall tab strip on 320 px screens - (e59186f) - 0xdev
- (**web**) wrap the firewall rules toolbar and rows on phones - (7d67f29) - 0xdev
- (**web**) keep the Addons scope selector on screen on phones - (aaa2bff) - 0xdev
- (**web**) wrap the Themes header actions on narrow screens - (b2bc614) - 0xdev
- (**web**) stack the theme workspace header on phones - (0bd1041) - 0xdev
- (**web**) make the block page editor readable in light mode - (866f160) - 0xdev
- (**web**) draw the bot protection policy radios from admin tokens - (ebcb96c) - 0xdev
- (**web**) wrap the member invite row on phones - (cacf79f) - 0xdev
- (**web**) give the instance policy as the locked Portal's reason - (2f554e2) - 0xdev
- (**web**) show the effective instance default on inherited space rows - (b7381a0) - 0xdev
- (**web**) select the floating admin bar when no style is stored - (760b69a) - 0xdev
- show why an invalid space accent color is not saved - (c88ff5b) - 0xdev
- stop asking for a restart after toggling Tinymist - (c1e62c1) - 0xdev
- let the server start the one rebuild after a settings save - (4ff86e0) - 0xdev
- let the server say which saved settings wait for a restart - (2292014) - 0xdev
- report unreadable disk figures on the dashboard as not measured - (eaa338b) - 0xdev
- store the base URL without a trailing slash - (144b481) - 0xdev
- bound invite lifetime to 1-8760 hours and show the saved value - (7179535) - 0xdev
- refuse a base URL that is not an absolute http(s) URL - (4e39984) - 0xdev
- create self-registered accounts as regular users - (d6ce6fd) - 0xdev
- measure the database files the server actually opens - (a2c31cc) - 0xdev
#### Tests
- (**engine**) stop preview tests sharing the compiler pool with builds - (dd37685) - 0xdev
- (**web**) follow the rebuild a navigation links save starts - (ed016c3) - 0xdev
- (**web**) expect the palette's space command to open /s/<slug> - (1cf43ef) - 0xdev
- (**web**) keep private posts private through editor saves - (fb06c6d) - 0xdev
- (**web**) measure the theme workspace after resize observers run - (df36fbe) - 0xdev
- (**web**) count the four new English locale strings - (a573edf) - 0xdev
- (**web**) check the Addons effect buttons with find() - (cbebaa4) - 0xdev
- (**web**) count the three new English messages - (a4724b4) - 0xdev
#### Refactoring
- (**engine**) move IP reputation hot-apply into its own module - (a8fd4e5) - 0xdev
- (**engine**) move the settings manifest table into its own file - (523086b) - 0xdev
#### Miscellaneous Chores
- merge visibility, registration and settings fixes - (607e0ca) - 0xdev
- update shared monodev tooling - (fad1cd9) - 0xdev
- merge admin UI fixes and the image build fix - (c647d12) - 0xdev

- - -
## 1.0.0-rc.20 - 2026-10-21
#### Bug Fixes
- (**deps**) update rustls-webpki and webpki root certificates - (396e256) - 0xdev
- (**engine**) index post timestamps after the source write - (f4318a0) - 0xdev
- (**web**) focus a new section's name in the page editor - (a0464b2) - 0xdev
- (**web**) highlight the space Portal from settings search - (acdbb81) - 0xdev
#### Tests
- (**web**) update stale selectors and expectations - (9939bdb) - 0xdev
- (**web**) cover space-level media privacy - (5adfe68) - 0xdev
- (**web**) follow the shared Portal editor in browser tests - (e77416e) - 0xdev
- (**web**) make seeded posts exact - (788baeb) - 0xdev
- (**web**) wait for asynchronous builds in browser tests - (4755ba4) - 0xdev
#### Build system
- (**ci**) build cargo-cyclonedx from pinned, patched source - (3a31774) - 0xdev
- verify the offline Tinymist source revision - (8b5a594) - 0xdev
#### Refactoring
- (**web**) separate editor picker browser tests - (f677e43) - 0xdev
#### Miscellaneous Chores
- update shared monodev tooling - (bd37a29) - 0xdev

- - -
## 1.0.0-rc.19 - 2026-10-18
#### Bug Fixes
- (**ci**) verify the pinned cargo-vet installer before use - (5e07217) - 0xdev
- (**media**) publish originals safely and offload storage mutations - (b3aa865) - 0xdev
- (**security**) enforce revocation and versioned media authority - (b001563) - 0xdev
- (**security**) bound provider cache and amortize expiry work - (0b18793) - 0xdev
- (**web**) resolve locale warnings and isolate frontend test effects - (b5bf6be) - 0xdev
- (**web**) resolve test noise and frontend bundle warnings - (c6f061c) - 0xdev
- resolve strict Python helper typing - (6e3867c) - 0xdev
#### Performance Improvements
- (**ci**) parallelize independent Rust tests - (7b6db2e) - 0xdev
#### Tests
- (**web**) keep process fixtures in the Node environment - (d2ec10b) - 0xdev
- stabilize native publication and isolation fixtures - (ab6cac3) - 0xdev
- select worker counts from CI resource limits - (76e03ca) - 0xdev
- decouple pool expiry from fixture startup - (c99ebe2) - 0xdev
- reserve independent ports for isolation probes - (3c3a372) - 0xdev
#### Refactoring
- (**auth**) extract transient state tests - (eb2f775) - 0xdev
- (**content**) extract signatures blocks and space tests - (432a5f3) - 0xdev
- (**db**) extract worker job tests - (77e498d) - 0xdev
- (**media**) extract tool confinement tests - (bdbf26c) - 0xdev
- (**security**) extract crawler tests and provider quotas - (ab7b9af) - 0xdev
- separate engine rendering and test topics - (689e522) - 0xdev
- split worker route tests by behavior - (9343438) - 0xdev
- extract media move handler tests - (40de9a6) - 0xdev
- extract media listing and upload handlers - (d3eb5d4) - 0xdev
- extract authentication tests and reputation cache - (e9720fa) - 0xdev

- - -
## 1.0.0-rc.18 - 2026-10-18
#### Bug Fixes
- gate server-only code and reject compiler warnings - (68d65bf) - 0xdev

- - -
## 1.0.0-rc.17 - 2026-10-18
#### Bug Fixes
- (**release**) generate changelogs from the previous release - (880e05e) - 0xdev
#### Tests
- (**web**) budget the brace stress case for shared CI runners - (c2ccbe0) - 0xdev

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
