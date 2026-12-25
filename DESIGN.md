---
version: alpha
name: SaveKnot
description: A local-first game save monitor drawn as one continuous, zoomable instrument panel.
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
  card: "4px"
  dialog: "6px"
---

# SaveKnot Design System

## Overview

### Creative North Star

One instrument panel that goes as deep as you do. Nothing is a page you load; everything is already there, small, and shows more of itself as it comes closer. Near-black surfaces, hairlines, and a single live accent keep attention on the saves.

The interaction and mood follow [Continuous UI](https://github.com/chuanqisun/continuous-ui) by Sun Chuanqi.

### Product context and register

- **Audience and primary job:** Desktop players managing local snapshots and optional Cloudflare R2 sync.
- **Usage scene:** Desktop dashboard used to inspect game saves, restore versions, and adjust background tasks.
- **Register:** Product utility. Plain words for people who play games, not for people who run servers.
- **Memorable signature:** The unbroken zoom from every game to one file in one backup.
- **Anti-references:** Page transitions that pretend to be zooms, cards that change content without changing size, decoration that competes with status.
- **Token ownership:** `ui/app/src/theme.rs` is the runtime source of every color and size. This file mirrors it. A test there holds all text to 4.5:1 contrast on every surface.

## Colors

The background is `#05080e`, cards are `#0b1018`, and the card in focus rises to `#101824`. Lines are `#1b2636`, or `#32435a` when they need to be seen. The accent marks the main action, focus, and things waiting to happen. Cyan (`#38e8ff`) is the default; Lime (`#c8f55c`), Violet (`#b29cff`), and Coral (`#ff8f76`) are choices. Green means fine, amber needs attention, red failed or destroys. Those three keep their meaning under every accent, and always come with words.

## Typography

Space Grotesk for names and sentences, bold for titles. IBM Plex Mono for times, sizes, counts, and paths, so figures line up. Text keeps its size while cards grow; growing cards show more text, not larger text. Only titles grow, from 14 to 26 points.

## Layout

A 46 point bar on top holds the path so far, the arrangement, and search. A 28 point bar below holds the connection, running work, and the depth marker. Between them is the canvas.

Every node uses the same page: its name, status, actions, and facts in a 300 point column, and the cards inside it to the right. Narrow windows stack the two.

Four arrangements hold the same cards. **Cluster** groups by what needs attention or by time. **Ring** puts cards around the edge in order. **Grid** gives each card the most room. **List** compares one line per card.

## Levels of detail

| Card size | Shows |
|---|---|
| Under 46 × 15 | A block in the color of its status |
| One line | Name and one figure, then status and time when wide |
| Taller than 54 | Name and status |
| Taller still | Facts, one line at a time as they fit |
| Over 190 × 104 | Picture |
| Over about 230 wide | The cards inside |
| Whole window | Everything, with working buttons |

New detail fades in where it will stay. It never pushes what is already there.

## Components

- **Cards** have a 2 point edge in the color of their status and a hairline border. The card in focus gets corner brackets.
- **Lens:** a small card under the pointer opens in place and its neighbors step aside. Cards that already show their details stay put.
- **Buttons:** solid accent for the one main action, outlined for the rest, red text for anything destructive.
- **Dialogs** state the consequence in a sentence and repeat the action on the button.
- **Messages** appear at the bottom right and stay longer when something failed.

## Motion

Zoom follows the hand and eases out. Cards glide to a new arrangement in under half a second. Trips across several levels speed up with distance. Nothing moves on its own while the view is at rest, apart from the bar of a running sync. Reduced motion makes every move immediate.

## Do's and Don'ts

- **Do** decide what a card shows from its size on screen, never from a mode.
- **Do** keep each fact in the same place between a card and its page.
- **Don't** fetch anything because the view moved. Wait until it rests.
- **Don't** use color as the only sign of a warning or a destructive action.
