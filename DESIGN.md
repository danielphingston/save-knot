---
version: alpha
name: SaveKnot
description: A local-first game save monitor where games and settings orbit a center you can zoom into.
colors:
  primary: "#38e8ff"
  background: "#05080e"
  surface: "#0b1018"
  raised: "#101824"
  line: "#1b2636"
  line-strong: "#32435a"
  text: "#eef4fb"
  text-soft: "#aebed0"
  text-faint: "#8091a7"
  good: "#52d69a"
  warn: "#ffb84d"
  bad: "#ff6b60"
typography:
  sans:
    fontFamily: "Space Grotesk"
  mono:
    fontFamily: "IBM Plex Mono"
rounded:
  control: "4px"
  dialog: "6px"
---

# SaveKnot Design System

## Overview

### Creative North Star

A small universe of your games. The library sits in the middle, settings circle it, and every game has its place on the orbits around them. Scrolling flies toward whatever is under the pointer, and it says more about itself the closer it gets: a picture, a name, a status, facts, buttons, and then its own backups in orbit. Near-black space, hairline orbits, and a single live accent keep attention on the games.

The unbroken zoom follows [Continuous UI](https://github.com/chuanqisun/continuous-ui) by Sun Chuanqi.

### Product context and register

- **Audience and primary job:** Desktop players managing local snapshots and optional Cloudflare R2 sync.
- **Usage scene:** Desktop dashboard used to inspect game saves, restore versions, and adjust background tasks.
- **Register:** Product utility. Plain words for people who play games, not for people who run servers.
- **Memorable signature:** Game icons turning around the center, and the unbroken zoom from all of them to one file in one backup.
- **Anti-references:** Page transitions that pretend to be zooms, motion that makes something hard to click, decoration that competes with status.
- **Token ownership:** `ui/app/src/theme.rs` is the runtime source of every color and size. This file mirrors it. A test there holds all text to 4.5:1 contrast on every surface.

## Colors

The background is `#05080e` with two faint clouds of color far behind everything. Discs shade from `#101824` to `#0b1018`. Lines and orbits are `#1b2636`, or `#32435a` when they need to be seen. The accent marks the main action, focus, and things waiting to happen. Cyan (`#38e8ff`) is the default; Lime (`#c8f55c`), Violet (`#b29cff`), and Coral (`#ff8f76`) are choices. Green means fine, amber needs attention, red failed or destroys. Those three keep their meaning under every accent, and always come with words. A game without a picture gets its initials on one of nine color pairs, always the same one.

## Typography

Space Grotesk for names and sentences, bold for titles. IBM Plex Mono for times, sizes, counts, and paths, so figures line up. Text keeps its size while bodies grow; growing bodies show more text, not larger text.

## Orbits

The library is the center. Seven settings share the first orbit. Games fill the orbits after that, the most recent closest in; Sort changes what closest means. Orbits are ellipses that take the shape of the window.

Any number of games has to fit without scrolling:

1. A few games get large icons on one or two orbits.
2. As the library grows, all icons shrink together, down to 60% of the largest size.
3. After that the inner orbit keeps its size, and each orbit further out is a fixed fraction smaller. However many games there are, the orbits end inside the window. The rim turns to dust, and zooming in turns dust back into icons.

Search and filters bring matching games to the inner orbits, where they are large again. The rest wait as dust on the rim.

Around a game are its save locations, its skipped files, and its backups, newest first. Around a backup or a folder are its folders and files, changed ones first. Activity and ignored games work the same way.

## Levels of detail

| Radius on screen | Shows |
|---|---|
| Under 2.6 | A speck in the game's color |
| 9 | Its picture |
| 14, with room around it | Its name |
| More room | Status, last backup, size, and cloud state, one line at a time |
| 30% of a page | Its own orbits |
| 40% of a page | Its page inside the disc, one row at a time as each fits |
| Filling the view | Working buttons |
| Up to the height of the window | The rest of the page |

New detail fades in where it will stay. It never pushes what is already there.

A 46 point strip on top holds the path so far and search. A 30 point strip below holds the connection, how many games need what, and running work. Both float over the orbits.

## Components

- **Bodies** are discs with a rim in the color of their status. The rim around a game also shows how much of its history is in R2. An exclamation mark flags a game without save files.
- **Under the pointer** a body swells, the orbits hold still, and everything known about it appears beside it.
- **The center** shows the number of games and the connection. A sync fills the ring around it, and dots travel to Cloudflare R2 while backups upload.
- **News:** a wave leaves a game that was just backed up, uploaded, or restored.
- **Buttons:** solid accent for the one main action, outlined for the rest, red text for anything destructive.
- **Dialogs** state the consequence in a sentence and repeat the action on the button.
- **Messages** appear at the bottom right and stay longer when something failed.

## Motion

Orbits turn slowly, the inner ones faster. They hold still while something is under the pointer or being zoomed into, and come to rest after 90 seconds without input. Dragging turns them by hand. Space or Appearance stops them for good.

Zoom follows the hand and eases out. A body drifts to the middle just in time to fill the view. Trips across several levels speed up with distance. Bodies glide to a new orbit in under a second. Reduced motion stops the orbits and makes every move immediate.

## Do's and Don'ts

- **Do** decide what a body shows from its size on screen, never from a mode.
- **Do** hold still whatever the pointer is over.
- **Don't** fetch anything because the view moved. Wait until it rests.
- **Don't** use color as the only sign of a warning or a destructive action.
