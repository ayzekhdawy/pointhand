// SPDX-License-Identifier: Apache-2.0
//! The help text, the only thing an AI needs to read to use `ph`.

pub const HELP: &str = "\
ph - control this Windows PC. Every command prints what happened (ok/fail, time, what is in front now).

LOOK
  ph state                 what is in front, open windows, running motion
  ph windows               all windows
  ph see [text]            clickable things in the front window, numbered; with text, only matches
  ph text [words]          words the window shows, read from its picture on this PC (videos, images); numbered
  ph tap <number|words>    click a line `ph text` read
  ph read                  text of the front window (short)

ACT
  ph open <app|url|file>   open and wait until it is in front (chrome, notepad, youtube.com ...)
  ph go <url|search>       in the front browser: address bar, type, Enter; waits for the page
  ph focus <window text>   bring a window to the front
  ph click <n|text>        click item n from `ph see`, or the first item whose name has text
  ph type <text>           type into the focused field
  ph key <keys>            press keys: enter, esc, ctrl+l, alt+tab, space, k ...
  ph close                 close the front window (not an AI app or terminal unless `ph close --force`)

MOTION (keeps going until changed or stopped; the user's own mouse also stops it)
  ph scroll [down|up] [1-6]   start scrolling the front window (default down, speed 2)
  ph faster | ph slower       one speed step
  ph stop                     stop motion and speech at once

WAIT AND ACT (the core watches; you do not need to check again)
  ph when \"Atla|Reklamı atla|Skip\" click [seconds]   click it the moment it appears (default 60 s)

SET UP
  ph setup claude|codex|gemini|cursor   show the short note that tells that AI tool about ph; add --yes to write it, --remove to take it out

CHECK
  ph doctor                what works and what is missing on this PC
  ph version               version, and whether the background core runs
  add --json to any command for one JSON object: {\"ok\", \"ms\", \"say\", \"lines\"}

FRAME
  ph live [on|off]         the frame around the screen stays lit while live mode is on (the reflex listener turns it on and off)

VOICE
  ph say <text>            speak aloud (Turkish voice), returns at once

MANY STEPS IN ONE CALL (fast: no model turn between steps)
  ph do \"open chrome; go youtube.com; scroll down 3\"

Aliases: durum=state, ac/aç=open, git=go, tikla/tıkla=click, yaz=type, tus/tuş=key,
kaydir/kaydır=scroll, hizli/hızlı=faster, yavas/yavaş=slower, dur=stop, soyle/söyle=say, gor/gör=see, olunca=when, canli/canlı=live
";
