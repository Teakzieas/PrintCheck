# Showcase work: status

Goal: demo test cases, a short showcase video, and a landing page at https://PrintCheck.divyessh.my (Cloudflare Workers static assets).

Decisions:
- Recorder and editor: ffmpeg (installed via winget, Gyan.FFmpeg). Screen capture with gdigrab.
- Smooth camera moves come from a scripted demo mode in the viewer (`--view <dir> --demo`), recorded for real.
- No music unless the owner supplies a track.
- The over-the-top "made with AI" jokes go on the landing page only. The GitHub repo, commits and README stay free of AI credit; they only link to the page.
- Domain: PrintCheck.divyessh.my (custom domain on the owner's Cloudflare account; wrangler is logged in).

Paths:
- ffmpeg: %LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.1-full_build\bin\ffmpeg.exe
- Full sample G-code: samples/*.gcode.3mf (not in git)
- Demo cases: showcase/cases/ (generated, not in git)
- Raw recordings: showcase/raw/, edited output: showcase/out/
- Site source: site/

Steps:
- [x] Permissions, ffmpeg, hourly auto-resume
- [ ] 1. Demo cases generator (`printcheck --make-case`) and tests (tests/showcase.rs)
- [ ] 2. Scripted demo mode in the viewer
- [ ] 3. Record scenes into showcase/raw/
- [ ] 4. Edit: showcase/out/printcheck-showcase.mp4, hero loop (webm/mp4), README gif
- [ ] 5. Landing page in site/
- [ ] 6. Deploy with wrangler to PrintCheck.divyessh.my and verify it loads
- [ ] 7. Commit, link the page and video from the README, push, final report
