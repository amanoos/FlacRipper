FlacRipper
==========

Rips an audio CD to FLAC files, reading every sector at least twice and saying plainly how
sure it is. It is read-only toward your drive and never writes to the disc. The window's Eject
button only asks Windows to open the tray (never while a rip runs); close the tray by hand.

What is in this folder
  flacripper.exe   the window: look at the disc, find its names, rip it
  discovery.exe    the same engine as a command-line tool (run it with --help)
  check-this-pc.ps1  a start-up check: run it to see whether this PC can run the program
                     (powershell -ExecutionPolicy Bypass -File check-this-pc.ps1); it changes
                     nothing and writes check-this-pc-result.txt next to itself
  SHA256SUMS.txt   checksums of the files, to check the download
  README.txt       this file

What it needs
  Windows 10 or 11, 64-bit, with an optical drive. No installer and no administrator rights.
  The Microsoft Edge WebView2 Runtime, which is part of Windows 11 and of current Microsoft Edge.
  On a machine without it the program tells you so; install the Evergreen runtime from
  Microsoft and start it again.

How to use it
  1. Put an audio CD in the drive and start flacripper.exe.
  2. The window shows the drive and the disc's table of contents.
  3. The window asks MusicBrainz for the album and track names by itself when a disc is loaded
     (one request; no account, key or setup; nothing is sent if the answer for this disc is
     already saved). Choose the release that matches your disc. If MusicBrainz knows nothing
     about the disc, a field appears to search by album name: Search sends one request with the
     words you typed and the disc's number of tracks, and choosing a result asks once more for
     that release's track list. If MusicBrainz fails or lists nothing,
     the CUETools database (CTDB) is asked once with the disc's table of contents; its releases
     say where they come from and are never chosen for you. "Try other sources" asks CTDB when
     MusicBrainz's releases are not the right one. If neither can be asked, "Look up names
     online" appears for trying again; it shows what would be sent and asks first.
     Found the right release on musicbrainz.org yourself? Paste its address (or its ID) into
     "MusicBrainz release address" and press "Look up this release": one request for that
     release alone is sent (only its ID leaves the program), the release is shown, and "Use
     this release" keeps it if its discs fit this one.
  4. As soon as a release is chosen (by you, or by itself when there is one exact match) the
     window asks the Cover Art Archive for its front cover and shows it before ripping; the
     rip then uses that cover as it is. If that fails, "Get the cover now" appears for trying
     again; it shows the request and asks first.
     You can also drop your own JPEG or PNG (up to 5 MB) on the window to use it as the
     cover; nothing is sent.
  5. Press "Rip this disc". If it would still need to fetch the cover it asks first, the same way.
  6. Watch the progress; Cancel stops it at the next safe point. A track that will not read is
     given up on after 30 minutes and the rip moves on to the next one (the whole disc gets 10
     hours); the result lists the tracks that failed and why. At the end the window shows
     what happened to every track and where the files are, and an activity report: per track
     the reading time, read speed, FLAC and check time, re-reads, and how small the FLAC file
     is next to the audio, with a total row.

A processed copy (optional)
  "Export with a sound profile", further down in the window, makes a second copy of a disc you
  have ripped with its sound changed a little (gain and equaliser). Choose the album, the sound
  profile and 24 or 16 bits per sample, and press Export. The copy goes to the Enhanced folder in
  your output folder, and its tags say that it was processed. Your ripped files are only read,
  never changed, and nothing is sent over the network. 24 bits keep the precision of the
  processing; they add no detail that was not on the CD.
  Reference changes nothing, Warm lifts the bass a little, Detail lifts the treble a little.
  Your own profiles are .json files in a folder named sound-profiles in this folder.

What "secure" means
  Every sector was read at least twice, with the drive's cache flushed between the reads, and
  the reads matched. It does not mean the audio is guaranteed accurate, and a missing database
  match does not mean a rip is bad. The result screen says so too.

Where things go
  The program is portable: unzip it into any folder and run flacripper.exe there. It keeps its
  files in the folder that holds flacripper.exe (not in your profile or the registry), and needs
  nothing on the command line.
  Your rips:     the output folder in Settings (default: the Rips folder in this folder). Each
                 disc gets its own folder made from its names, Artist\Year - Album, with a
                 Disc N folder inside for an album of several discs; a disc with no names gets
                 "Unknown Album - <disc id>". The FLAC files, CUE sheet, rip logs, scan, cover
                 and summary all go in that folder.
  Your settings: settings.json in this folder (the output folder and, if you enter one, your
                 own contact), made the first time you save a setting
  Your drives:   drives.json in this folder, built the first time you start the program: for
                 each optical drive, what it says about itself and whether it can be used. You
                 can set a read offset for a drive under "Your drives"; it is applied when you
                 rip with that drive. Use "Build the profile again" after a new drive is fitted.
  Speed history: history.json in this folder (numbers only), used for the time estimate
  Window cache:  the WebView2Data folder in this folder
  Error reports: error.txt in this folder, only if the program cannot start
  To move it, copy the whole folder. If you entered your own contact it is in settings.json:
  delete that file before you give this folder to anyone else.

Network use
  The MusicBrainz lookup goes out by itself when a disc is loaded; the cover lookup only after
  you confirm it. The window talks only to musicbrainz.org (disc lookup),
  db.cue.tools (names, only when MusicBrainz cannot give them or you ask) and
  coverartarchive.org (cover, which may redirect to archive.org). The command line program,
  discovery.exe, sends nothing unless you ask for it: --online for those three, rip --ctdb for
  one lookup at db.cue.tools (the CUETools database, sent only the table of contents), and
  report --online-lookups to fetch the drive-offset list from accuraterip.com. None of them
  needs an account or a key. MusicBrainz asks every program to identify itself, so each request
  to it or for a cover carries the program's name and version and the address of this project's page
  (https://github.com/amanoos/FlacRipper) in its User-Agent, and nothing else about you. In
  Settings you can enter a contact of your own to be sent instead; it is stored only in the
  settings file, never in a rip log or next to your music. MusicBrainz data is used for
  personal, non-commercial purposes only.

Removing it
  Delete this folder. Nothing is kept anywhere else (your rips stay wherever you saved them).

Known limits of this version
  - The program is not code-signed, so Windows may warn the first time you run it.
  - This drive's validated read offset cannot cover a disc's last track, so rips use the drive's
    native alignment; the result screen says so. A rip cannot reach the "matches a database
    entry" state without a validated offset.
  - AccurateRip lookups are not included.
  - It rips one disc at a time and replaces nothing: if the files already exist it stops and
    tells you.
