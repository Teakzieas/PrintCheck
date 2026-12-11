#!/usr/bin/env bash
# Cuts the recorded scenes into the showcase video, the clips for the landing page,
# a poster frame and a GIF for the README. Run from anywhere: bash showcase/edit.sh
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
FF="$(cygpath -u "$LOCALAPPDATA")/Microsoft/WinGet/Packages/Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe/ffmpeg-9.1-full_build/bin/ffmpeg.exe"
RAW="$HERE/raw"; TMP="$HERE/out/tmp"; OUT="$HERE/out"; MEDIA="$ROOT/site/public/media"
mkdir -p "$TMP" "$OUT" "$MEDIA"
FONT='C\:/Windows/Fonts/seguisb.ttf'
FONTB='C\:/Windows/Fonts/segoeuib.ttf'
ENC=(-c:v libx264 -preset slow -crf 17 -pix_fmt yuv420p -r 30 -an)
ff() { "$FF" -y -loglevel error "$@"; }

# A caption in the lower left: a dark plate with the text on it.
caption() { # $1 text, $2 optional smaller second line
  local f="drawbox=x=60:y=ih-190:w=iw-120:h=120:color=0x0a0c10@0.78:t=fill,drawtext=fontfile='$FONTB':text='$1':fontcolor=white:fontsize=54:x=96:y=h-176"
  if [ -n "${2:-}" ]; then f="$f,drawtext=fontfile='$FONT':text='$2':fontcolor=0x9aa3b5:fontsize=30:x=98:y=h-112"; fi
  echo "$f"
}

# seg <name> <source> <start> <end> <speed> <caption> [second line]
N=0; LIST="$TMP/list.txt"; : > "$LIST"
seg() {
  N=$((N+1)); local out; out="$TMP/$(printf '%02d' $N)-$1.mp4"
  local cap; cap="$(caption "$6" "${7:-}")"
  ff -ss "$3" -to "$4" -i "$RAW/$2.mp4" -vf "setpts=PTS/$5,fps=30,$cap,fade=t=in:st=0:d=0.18" "${ENC[@]}" "$out"
  echo "file '$(cygpath -m "$out")'" >> "$LIST"
}

# card <name> <seconds> <big text> <small text>: the logo on the page colour with two lines of text.
card() {
  N=$((N+1)); local out; out="$TMP/$(printf '%02d' $N)-$1.mp4"
  ff -f lavfi -i "color=c=0x0a0c10:s=1920x1080:r=30:d=$2" -loop 1 -t "$2" -i "$ROOT/docs/images/logo.png" \
     -filter_complex "[1:v]scale=220:220[l];[0:v][l]overlay=(W-w)/2:250,drawtext=fontfile='$FONTB':text='$3':fontcolor=white:fontsize=92:x=(w-text_w)/2:y=520,drawtext=fontfile='$FONT':text='$4':fontcolor=0x26c6b0:fontsize=40:x=(w-text_w)/2:y=650,fade=t=in:st=0:d=0.25,fade=t=out:st=$(awk "BEGIN{print $2-0.25}"):d=0.25" \
     "${ENC[@]}" "$out"
  echo "file '$(cygpath -m "$out")'" >> "$LIST"
}

# ---- the showcase
card intro 1.8 "PrintCheck" "See what your sliced print will really do"
seg spin      tour 0.7  6.1  1.35 "The whole print, in 3D" "model, supports, support interface, brim"
seg cut       tour 6.2  9.3  1.2  "Cut it open at any layer"
seg overhang  tour 9.5  13.7 1.0  "The overhang slider" "orange has nothing under it, yellow is supported"
seg map       tour 13.9 15.5 1.0  "Top-down map of every support"
seg chart     tour 16.9 20.1 1.0  "Every fan and both nozzles" "by layer, or by print time"
seg table     tour 21.2 23.5 1.0  "Every filament change, before and after"
seg checklist tour 24.6 28.1 1.15 "A checklist with evidence"
card oops 1.3 "Forgot the supports?" "it notices"
seg nosup     no-supports 0.2 6.8 1.25 "No support material in this file" "9 large areas printed over nothing"
seg nosup2    no-supports 7.2 10.6 1.0 "And it tells you why"
seg wall      tall-wall 1.4 6.8 1.4 "A tall thin wall on a tiny footprint" "flagged before it tips over"
card outro 2.6 "printcheck.divyessh.my" "Free and open source. Windows. Made for Bambu Studio."
ff -f concat -safe 0 -i "$LIST" -c copy "$OUT/printcheck-showcase.mp4"

# ---- for the landing page: smaller files
web() { ff -i "$1" -vf "scale=1280:-2" -c:v libx264 -preset slow -crf "${3:-25}" -pix_fmt yuv420p -movflags +faststart -an "$2"; }
web "$OUT/printcheck-showcase.mp4" "$MEDIA/showcase.mp4" 24
clip() { ff -ss "$2" -to "$3" -i "$RAW/$1.mp4" -vf "scale=1280:-2,fps=30" -c:v libx264 -preset slow -crf 26 -pix_fmt yuv420p -movflags +faststart -an "$MEDIA/clip-$4.mp4"; }
clip tour 0.7 9.3 model
clip tour 9.5 13.7 overhang
clip tour 16.9 20.1 chart
clip tour 21.2 23.5 table
clip tour 24.6 28.1 checklist
clip no-supports 0.2 10.6 no-supports
clip tall-wall 0.4 10.6 tall-wall
ff -ss 4.2 -i "$RAW/tour.mp4" -frames:v 1 -vf "scale=1280:-2" -q:v 3 "$MEDIA/poster.jpg"

# ---- for the README: a short GIF of the spin and the overhang slider
ff -ss 0.7 -to 4.6 -i "$RAW/tour.mp4" -ss 9.6 -to 13.4 -i "$RAW/tour.mp4" \
   -filter_complex "[0:v]setpts=PTS/1.3[a];[1:v]setpts=PTS/1.1[b];[a][b]concat=n=2:v=1,fps=12,scale=720:-2:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=96[p];[s1][p]paletteuse=dither=bayer:bayer_scale=4" \
   "$ROOT/docs/images/showcase.gif"

ls -la "$OUT"/*.mp4 "$MEDIA" "$ROOT/docs/images/showcase.gif"
