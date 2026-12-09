#!/bin/sh
# Sends the hardware test jobs one after the other.
#
#   sh tests/hardware/run.sh [first-step]
#
# Each step sends one job, says what to look for, and waits. Check the
# laser's panel, press Start, look at the result, then press Enter here.
# Give a step number to start from that step, such as after a problem.
# QUEUE names the printer; the default is M300.
set -eu

dir=$(cd "$(dirname "$0")" && pwd)
queue=${QUEUE:-M300}
first=${1:-1}

step() {
    number=$1 file=$2 title=$3
    shift 3
    [ "$number" -ge "$first" ] || return 0
    printf '\n=== Step %s of 7: %s ===\n' "$number" "$title"
    printf '%s\n' "$EXPECT"
    printf '\nPress Enter to send the job, or Ctrl-C to stop. '
    read -r _
    lp -d "$queue" -t "$number-test" -o Profile=wood "$@" "$dir/$file"
    printf 'Sent. Panel: power 100, speed 33, 500 PPI. Press Start, check, then press Enter. '
    read -r _
}

cat <<'TEXT'
Hardware test for the M-300 driver: 7 jobs on one sheet.

Sheet: 3 mm plywood, at least 420 x 140 mm, pushed into the top-left corner of the bed.
If the sheet does not reach the other three bed corners, put masking tape
on the table there, 15 mm in from both edges, to catch the corner marks.
Focus on the sheet, extraction on, lid closed, stay at the machine.
All jobs use the Wood profile. Clear the laser's memory before you begin.
TEXT

EXPECT='Where: top row, and a small mark 15 mm inside each corner of the bed.
The corner marks run at low power (10 %), so they only mark tape or wood.
Takes: about 2 minutes.
Watch the order: two black areas are engraved first (the right one faster),
then red, then the corner marks, then the fourth square, which is traced TWICE.
Check:
  [ ] first red square measures 20.0 x 20.0 mm and is closed
  [ ] second red square: the circle inside was cut BEFORE the square around it
  [ ] fourth square (not cut through) was traced twice
  [ ] two engraved rectangles, the right one lighter than the left
  [ ] four corner marks, each 15 mm from both bed edges, nothing hit the limits'
step 1 1-cuts.pdf 'cutting, two engrave pens, bed corners' \
    -o pen-green-mode=engrave -o pen-green-power=100 -o pen-green-speed=60 -o pen-green-ppi=500 \
    -o pen-magenta-mode=cut -o pen-magenta-power=40 -o pen-magenta-speed=4.2 -o pen-magenta-ppi=500 \
    -o pen-magenta-passes=2 \
    -o pen-blue-power=10 -o pen-blue-speed=20

EXPECT='Where: second row, first patch from the left (30 x 20 mm).
Takes: about 1 minute. Every line is engraved moving left to right only.
Check:
  [ ] letter F, four fine lines, a dot, a shaded bar, inside a scored frame
  [ ] the F reads the right way round, and its edges are straight'
step 2 2-patch.pdf '1000 DPI, left to right' -o EngraveDPI=1000 -o RasterDirection=LeftToRight

EXPECT='Where: second row, second patch.
Takes: under 1 minute. The engraving starts at the BOTTOM of the patch.
Check:
  [ ] same picture as patch 1, same size, same position inside its frame'
step 3 3-patch.pdf '333 DPI, engrave from bottom' -o EngraveDPI=333 -o EngraveFrom=Bottom

EXPECT='Where: second row, third patch.
Takes: under 1 minute.
Check:
  [ ] same picture, size and position as patch 1
  [ ] the shaded bar fades from dark (left) to light (right), with a
      scattered grain instead of a regular pattern'
step 4 4-patch.pdf '250 DPI, error diffusion' -o EngraveDPI=250 -o Dither=ErrorDiffusion

EXPECT='Where: second row, fourth patch.
Takes: under 1 minute.
Check:
  [ ] the picture is MIRRORED: the F is back to front and the dot is on the left
  [ ] same size as the others, and it sits in the fourth position of the row'
step 5 5-patch-mirror.pdf '200 DPI, mirror' -o EngraveDPI=200 -o Mirror=On

EXPECT='Where: second row, fifth patch.
Takes: under 1 minute. The drawing is coloured and has a red outline.
Check:
  [ ] everything is engraved, in shades; NOTHING is cut or scored
  [ ] the frame is a thin engraved line, not a cut'
step 6 6-clipart.pdf '500 DPI, clipart mode' -o Clipart=On

EXPECT='Where: right of the other jobs, 150 x 100 mm, starting 250 mm from the left.
Takes: 15 minutes or more.
Check:
  [ ] the job arrives completely and runs to the end
  [ ] top third: ten steps from dark (left) to light (right)
  [ ] below: a smooth fade from dark to light
  [ ] the area measures 150 x 100 mm'
step 7 7-large.pdf 'large engraving with shades, 500 DPI'

printf '\nDone. Note anything that differed and tick docs/hardware-checklist.md.\n'
