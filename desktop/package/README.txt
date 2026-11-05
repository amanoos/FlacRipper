FlacRipper
==========

Rips an audio CD to FLAC files, reading every sector at least twice and saying plainly how
sure it is. It is read-only toward your drive and never writes to the disc.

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
  3. To get the album and track names, open Settings first and enter a contact (your name and a
     web address or e-mail). MusicBrainz asks every program to give one. Then press "Look up
     names online". The window shows exactly what would be sent and asks first; nothing is sent
     until you agree. Choose the release that matches your disc.
  4. Press "Rip this disc". If it would fetch the cover it asks first, the same way.
  5. Watch the progress; Cancel stops it at the next safe point. At the end the window shows
     what happened to every track and where the files are.

What "secure" means
  Every sector was read at least twice, with the drive's cache flushed between the reads, and
  the reads matched. It does not mean the audio is guaranteed accurate, and a missing database
  match does not mean a rip is bad. The result screen says so too.

Where things go
  Your rips:     the output folder in Settings (default: Music\FlacRipper in your profile)
  Your settings: %APPDATA%\FlacRipper\settings.json (the output folder and your contact)
  Error reports: %LOCALAPPDATA%\FlacRipper\error.txt, only if the program cannot start

Network use
  None unless you confirm it. When you do, it talks only to musicbrainz.org (disc lookup) and
  coverartarchive.org (cover, which may redirect to archive.org). Your contact is sent only in
  those requests and is stored only in the settings file, never in a rip log or next to your
  music. MusicBrainz data is used for personal, non-commercial purposes only.

Removing it
  Delete this folder, and %APPDATA%\FlacRipper if you want your settings gone too.

Known limits of this version
  - The program is not code-signed, so Windows may warn the first time you run it.
  - This drive's validated read offset cannot cover a disc's last track, so rips use the drive's
    native alignment; the result screen says so. A rip cannot reach the "matches a database
    entry" state without a validated offset.
  - AccurateRip lookups are not included.
  - It rips one disc at a time and replaces nothing: if the files already exist it stops and
    tells you.
