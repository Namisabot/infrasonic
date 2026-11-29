# Changelog

All notable changes to infrasonic are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The terminal player (tags `v*`), the
web player (`web-v*`) and the Android app (`android-v*`) are released on their own; each line
says which part it is about. Nothing has been released yet, so everything so far is under
Unreleased. How versions are made is in "Changelog and versions" in the README.

## [Unreleased]

### Added

- All players: plain lyrics with LRC time stamps (`[01:23.45]`) follow the song in the terminal
  and the web player too, as in the Android app.
- Terminal player: the successor of STMPS, with the STMPS keys and pages for browsing by folder
  or tag, the queue, playlists, search and the log; server profiles with the password from the
  system keyring, a command or the environment; import of an existing STMPS configuration;
  system media keys (MPRIS, Now Playing, SMTC) and cover art in Kitty, iTerm2 and Sixel
  terminals.
- Terminal player: a library page with album lists (newest, recently played, most played, top
  rated, A–Z, by year), genres, starred songs, bookmarks and the songs pinned for offline use.
- Terminal player: a lyrics page whose synchronised lyrics follow the music.
- Terminal player: a command palette (`:`) with every action of the page and commands such as
  `volume 40`, `seek 1:30`, `replaygain album` or `theme light`.
- Terminal player: configurable keys, themes and single colours, ratings (`*`), pinning for
  offline use (`O`), bookmarks (`b`), switching profiles (`F2`), and German texts.
- Terminal player: starts offline with the pinned songs when the server cannot be reached, or
  with `--offline`.
- All players: decoding of MP3, FLAC, Vorbis, Opus, AAC/ALAC and WAV/AIFF in Rust, without mpv
  or any other external player.
- All players: gapless playback for every format, also across sample rate changes, and AAC
  encoder delay and padding from MP4 edit lists.
- All players: ReplayGain (off, track, album, auto) from the server or the file tags, with
  preamp, fallback gain and clipping protection.
- All players: a size-limited audio cache that downloads the next songs ahead, songs pinned for
  offline use, scrobbling and syncing the queue with the server.
- All players: a ten band equalizer with a preamp and automatic headroom; changing it while
  playing, pausing, skipping and seeking no longer click.
- All players: crossfade that keeps albums gapless, playback speed from 0.5× to 3× that keeps
  the pitch, pausing after the current song, and resuming long tracks where they were left.
- `infrasonic-headless`: a player without user interface, also for `adb shell` on Android.
- Web player: a static site with the engine in WebAssembly, feeding an AudioWorklet for gapless
  playback, and the browser's audio element on iPhone and iPad and for internet radio.
- Web player: albums with sorting, genres and years, artist pages with biography, top songs and
  similar artists, playlists with drag and drop, the queue, synced lyrics, favorites, ratings,
  search, internet radio and shares; the queue is saved on the server, several servers as
  profiles, light and dark theme, English and German, Media Session, keyboard shortcuts, and it
  installs as an app (PWA).
- Web player: published on GitHub Pages and as the container image
  `ghcr.io/fionapreroll/infrasonic-web` (`:snapshot` follows `main`), with Compose examples, one
  of them behind Tailscale with HTTPS.
- Web player: works over plain HTTP in a home network, with the audio element instead of the
  AudioWorklet.
- Web player: the mouse wheel over the volume slider changes the volume, and the speaker icon
  mutes; one set of icons that looks the same in every browser.
- Web player: a double click on a song in a list or in the queue plays it right away.
- Web player: a MilkDrop visualizer (WebGPU, in Chrome, Edge, Safari 26 and Firefox on Windows
  and macOS) from what the engine plays (not with the browser's audio element, which iPhone and
  iPad use unless the engine is chosen): in the cover of the player bar, on a page of its own
  and in full screen, with the oscilloscope and spectrum waterfall, favorite and skipped
  presets, preset lists and a preset browser, the settings of the Android app's visualizer,
  the 24 starter presets, the full Cream of the Crop collection from the player's own site if
  asked for (kept in the browser, checked file by file) and ZIP files of presets of your own.
- Android: the app, with the library (album lists, artists, genres, folders, search, favorites,
  ratings, playlists, lyrics, podcasts, bookmarks, shares, the server jukebox and library scan),
  playback through the Rust engine with notification, lock screen, Bluetooth resume, Android
  Auto with voice search and a home screen widget, downloads for offline use with bit rates for
  Wi-Fi, mobile data and downloads, several servers, Material You themes, and English and German.
- Android: the GitHub build looks for new versions of itself if the user agrees, and installs
  them; the latest build is the release `android-latest`. The store build for Google Play and
  F-Droid has no update check.
- Android: an equalizer page with 13 presets, own presets and settings per output device.
- Android: a sleep timer with fade-out, swiping on the mini player, playback speed kept apart
  for music and spoken word, crossfade and resume settings, reordering the queue by dragging,
  start page rows (recently played, often played, newest, random), launcher shortcuts,
  automatic downloads of favorites over Wi-Fi, and synced lyrics from LRC.
- Android: tapping a tab again scrolls to the top; tapping search again focuses the field.
- Android: Settings › Appearance › Page transitions turns the page animation off.
- Android: the equalizer shows its frequency response as a graph with a point per band to drag,
  and three knobs for bass, mids and treble.
- Android: releases are checked to be reproducible and come with checksums and build
  provenance; the signing key is used only in a job of its own.
- Android: pages shown before open instantly from a memory cache and refresh in the background;
  the cover cache has a size limit (default 250 MB), and a new Storage section in the settings
  shows and limits what songs, covers and downloads use.
- Android: every long list gets a fast scroller (library, playlists, search, queue, podcasts,
  bookmarks, shares, jukebox): a thumb on the right edge to drag anywhere in the list, with the
  current letter in a bubble for artists, genres, folders and albums by name or artist, and the
  section for search results.
- Android: a visualizer (the button in the player) shows MilkDrop presets that follow what
  plays, without the microphone permission. 24 presets come with the app; the full Cream of
  the Crop collection (about 9,000 presets, 31 MB) is downloaded only on request in Settings ›
  Visualizer, where a check for newer collections can also be switched on.
- Android: the equalizer shows the spectrum of what plays behind its curve, as in studio
  equalizers: after the equalizer, or before and after it, smoothed fast, medium or slow, with
  peaks held if wanted (the "Spectrum" chip above the graph).
- Android: the visualizer also has an oscilloscope and a spectrum waterfall of its own, between
  the presets.
- Android: the visualizer shows in the player instead of the cover, in three sizes: in the cover,
  large from the top of the screen down to the controls, and full screen beside the notch with the
  controls floating over it. The size button, two fingers apart or together and turning the phone
  on its side change the size, and Back leaves full screen; swiping on the picture changes the
  preset, and the player remembers the cover or the visualizer and its size.
- Android: Settings › Visualizer, with a live preview: what the player opens with, how much the
  full-screen controls show at rest and after a touch, the title and bar apart from the buttons, a
  shade behind them, how long they stay, a small cover, hiding the system bars, a battery
  indicator (below 20 % by default) and the battery of the Bluetooth headphones or speaker (off by
  default; asks for the permission for nearby devices), the blend between presets, a new preset
  with every song, HD and 60 frames a second.
- Android: the visualizer shows each preset once, in random order, before one comes again, and
  goes on with the preset it showed when the player opens again. A long press on the picture
  holds the preset until you swipe to another one, and a lock flashes shut or open in the middle
  of the picture, like the star after a double tap; a lock in the visualizer bar shows it.
- Android: the visualizer's picture waits for the sound of each output so that it matches what
  you hear: 200 ms over Bluetooth from the start, 0 to 500 ms for each output in Settings ›
  Visualizer.
- Android: favorite and skipped presets. The visualizer bar has ⊘ to skip the preset on screen
  (with Undo for a few seconds just above the bar), its name to open the preset sheet and ★ for
  a favorite; a double tap on the picture makes a favorite too. Skipped presets never come up
  again, also not in your own lists.
- Android: the preset sheet: the preset with favorite, skip, add to a list and hold; the list the
  visualizer plays from (all, favorites, built-in, a category of the collection or a list of your
  own) in order or shuffled, and its presets to pick one, or all presets a search finds (the
  oscilloscope and the waterfall by their names too).
- Android: a preset of its own for a song: "For this song" in the preset sheet gives the preset
  on screen to the song that plays, and whenever that song plays the visualizer shows it and holds
  it until the song ends; a note in the visualizer bar shows it.
- Android: settings for the oscilloscope (wave, stereo or X-Y, afterglow, grid, bold line) and the
  waterfall (speed, frequency labels) in the preset sheet, each with nine color schemes, one of
  them from the colors of the cover; whether the built-in presets come up among all presets in
  Settings › Visualizer.
- Android: the preset browser (from the preset sheet or Settings › Visualizer), with a live
  preview: search the presets, filter them by favorites, skipped or category, mark them with ★
  and ⊘, and select several with a long press to add them to a list, mark or skip them; all lists
  with their counts and order, new lists, and your own lists to play, rename, delete and edit by
  dragging and removing presets.
- Android: the visualizer on a TV or second screen: while one is connected by cable or by screen
  mirroring (Miracast) and the app is open, it shows only the visualizer, full screen. The phone
  stays the player, and swiping, ★, ⊘ and the preset sheet on it change what the TV shows.
  Settings › Visualizer › On a TV or second screen turns it off.
- Android: the visualizer renders at 15 frames a second too, and at 90 or 120 where the display
  runs at them; the frame rate can show beside the battery in full screen. The leaf there, or
  Settings › Visualizer, saves energy with 15 frames a second at half the resolution.
- Android: in the full-screen visualizer, sliding up and down at the right edge of the screen
  changes its brightness, until full screen ends. The battery and the frame rate sit at the very
  top beside the notch, where the status bar would be.

### Changed

- Android: the full preset collection stays as it was downloaded instead of being unpacked, so it
  takes about 30 MB of storage instead of about 110 MB.
- All players: the songs after the playing one are downloaded one at a time, once the playing
  song is in, so prefetching never competes with playback.
- All players: playback goes on through changes of the output device and through network drops;
  a broken download resumes where it stopped.
- Android: page transitions take 250 ms instead of 700 ms.
- All players: "Accept self-signed certificate" trusts exactly the certificate the server
  presented first, by its fingerprint, instead of turning off every TLS check; a new
  certificate has to be trusted by hand.
- All players: responses from the server are read only up to a size limit, so a broken or
  hostile server cannot exhaust memory, and errors no longer contain login data.
- Terminal player: the configuration file with credentials is private before anything is
  written to it.
- Web player: links from the server only count as links if they are http or https; a
  Content-Security-Policy allows only the player's own scripts, and the container image forbids
  framing the player.
- Android: the cover provider is no longer open to other apps, and the media session gives
  library, search and what plays only to trusted apps; others may only play, pause and skip.

### Fixed

- Web player: scrobbling follows the rules of the other players: skipping ahead in a song no
  longer counts as listening to it, a song of unknown length counts after four minutes, and the
  play is sent with the time the song started.
- Web player: a song whose server has empty synchronised lyrics besides other lyrics shows those
  instead of none.
- Web player: a preset collection that holds one file twice in place of a missing one is no
  longer taken as complete.
- All players: a song that does not end, or one larger than 2 GB (512 MB on 32-bit phones), stops
  with an error instead of filling the memory until the player is killed; a cached or pinned
  download stops there too instead of filling the disk.
- Web player: songs are read in pieces up to 512 MB and those in memory take at most 1 GB
  together (each song once, no longer a second copy for playing), so that large hi-res files no
  longer bring the player down.
- All players: the song cache no longer mixes up two songs whose long ids begin alike, and a song
  downloaded in two qualities at once no longer ends up damaged in the cache.
- Android: after switching to another server, the position in a long song of the old one stays
  with that server instead of going to the new one.
- Android: synchronised lyrics with an offset from the server now appear sooner for a positive
  offset, as the OpenSubsonic API says and the other players do, instead of later; absurd time
  stamps in lyrics no longer turn into nonsense times.
- Android: tapping the open tab again goes back to its first page, and there to the top of its
  list; the tab stays marked on the pages opened from it. Right after the first setup, Back no
  longer goes through every tab opened before.
- Android: with the full preset collection installed, the app no longer offers to download it
  again at every start.
- All players: a paused player stays paused when the output device goes away, and pause works
  again at once; the Android app no longer hangs on "buffering" when a Bluetooth speaker is
  switched off.
- All players: when the output device goes away during playback, the new one goes on exactly
  where the old one stopped, instead of repeating the last moment.
- Android: playback no longer crashes the app when it starts.
- Android: the library loads after the first setup and at every start, instead of staying on
  "not connected".
- Android: saving the first server no longer leaves the app on "Connecting" for good.
- Android: the version code of the GitHub build counts every commit again, so the update check
  offers new builds.
- Android: covers of different servers with the same id no longer mix up.
- Android: the visualizer fills the whole screen on phones with a notch or camera hole instead of
  leaving a black bar at the top; its texts and buttons stay clear of the notch.
