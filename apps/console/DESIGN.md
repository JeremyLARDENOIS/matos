---
name: Matos Console
description: Studio console. Warm off-white ground, flat surfaces, black primary buttons, one blue accent, colour only for state.
colors:
  # Light theme (:root in src/styles.css)
  background: "#fafaf9"
  foreground: "#16181d"
  card: "#ffffff"
  tile: "#f2f2ef"
  primary: "#3d5df0"
  primary-foreground: "#ffffff"
  action: "#16181d"
  action-foreground: "#ffffff"
  secondary: "#f0f0ed"
  muted-foreground: "#6b6f76"
  destructive: "#c8414a"
  border: "#e8e8e4"
  hairline: "#efefeb"
  input: "#84888f"
  ring: "#3d5df0"
  link: "#2b47d1"
  rail: "#f7f7f5"
  rail-accent: "#eaeae6"
  signal-running: "#3d5df0"
  signal-success: "#187a40"
  signal-danger: "#c8414a"
  signal-attention: "#d49a2a"
  signal-attention-ink: "#8a6008"
  signal-neutral: "#5b606a"
  # Dark theme (.dark in src/styles.css), derived, not in the mockup
  background-dark: "#151513"
  foreground-dark: "#ecece8"
  card-dark: "#1c1c1a"
  tile-dark: "#242421"
  action-dark: "#ecece8"
  primary-dark: "#4964ee"
  faint: "#686c73"
  faint-dark: "#8a8d95"
  primary-ink: "#2b47d1"
  primary-ink-dark: "#8aa2ff"
  muted-foreground-dark: "#9c9c95"
  border-dark: "#2e2e2a"
  input-dark: "#787872"
  ring-dark: "#7a93ff"
  link-dark: "#8aa2ff"
  rail-dark: "#181816"
  rail-accent-dark: "#2a2a27"
  signal-running-dark: "#8aa2ff"
  signal-success-dark: "#3fb76a"
  signal-danger-dark: "#e8737a"
typography:
  page-title:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "34px"
    fontWeight: 600
    letterSpacing: "-0.04em"
  section-title:
    fontSize: "21px"
    fontWeight: 600
    letterSpacing: "-0.025em"
  body:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "13px"
    lineHeight: 1.4
  label:
    fontSize: "12px"
    fontWeight: 500
  mono:
    fontFamily: "'JetBrains Mono Variable', ui-monospace, Menlo, monospace"
    fontSize: "11.5px"
    fontFeature: "'tnum' 1, 'lnum' 1"
rounded:
  sm: "8px"
  md: "10px"
  lg: "12px"
  xl: "14px"
  card: "14px to 18px, squircle"
  pill: "999px"
spacing:
  unit: "4px"
  control: "28px"
  content: "1120px"
  settings: "760px"
  thread: "720px"
  rail-expanded: "256px"
  rail-collapsed: "64px"
---

# Design System: Matos Console

## Overview

A calm, premium working console: a warm off-white ground, flat white cards, large page titles and sections introduced by a title followed by a grey sentence. Pixel-art crabs stand for the agents. Human control (proposed → validated, approvals, audit) stays at the centre of every page.

The direction comes from the "Studio" mockup (2026-12-20, see `docs/specs/2026-12-console-studio/SPEC.md`). It replaces the look of the 2026-11-17 direction, not its structure: routes, domains and conventions are unchanged. Pages move to it lot by lot; until a page is redone it keeps its layout on the new tokens.

## Colors

- **Ground** (`background`), **card** (`card`, white, 1px `border`), **tile** (`tile`, a flat warm grey for start tiles and charts), **hover** (`secondary`, `muted`, `rail-accent`), **rule** (`border`, `hairline` for rules inside a card). Field strokes use `input`, kept at 3:1 on ground, card, tile, secondary and popover in both themes. `faint` (tags, table headers) is kept at 4.5:1 on ground, card and tile.
- **Action** (`action`): primary buttons are near-black in light, near-white in dark. Nothing else uses it.
- **Accent** (`primary`, `ring`, `link`): links, the focus ring, today's bar in charts. It is the only brand colour. Text in the accent colour uses `primary-ink` (`text-primary-ink`), never `primary`, which is a fill: `primary-ink` is kept at 4.5:1 on ground, card and tile in both themes.
- **Signals**: running blue, success green, danger red, attention amber, neutral grey, each with a `-soft` ground for badges.
- **Shadows**: almost none. `shadow-raised` lifts the tilted card of a start tile; `shadow-float` is for popovers and menus.

### Named Rules

**The State-Only Rule.** A signal colour carries a state and nothing else.

**The Amber Rule.** Amber (`signal-attention`) means a human must act or look: the Proposé column and its count, the counters of Tasks, Inbox and Approvals in the sidebar, the degraded realtime dot.

**The Token Rule.** Components use the token names of `src/styles.css`, never a raw hex value.

## Typography

Inter for text, JetBrains Mono for identifiers, paths, model names and figures. Tabular figures in every column.

- Page title: `text-page-title` (34px, 600, -0.04em), followed by one grey sentence.
- Section title: `text-section-title` (21px, 600, -0.025em) with its grey sentence on the same line, in regular weight.
- Body 13px for now; lists and tables stay at 13 to 14px with rows around 48px high.

## Shape

Continuous corners: add the `squircle` utility next to a `rounded-*` class. Browsers without `corner-shape` fall back to the plain radius. Cards 14 to 18px, controls 8 to 10px, pills 999px.

## Layout

Content is centred at 1120px on every page. Settings groups are 760px wide, aligned left. A task thread is a 720px column.

Breakpoints (Tailwind defaults, `useMediaQuery` in the shell):

- Under 768px (`md`): the sidebar becomes a top bar with a menu button that opens the navigation in a sheet. The breadcrumb bar wraps. Page paddings shrink to 20px. Tables scroll horizontally inside their container; the page never scrolls horizontally. The Composer is full width and its footer buttons wrap.
- 768px to 1023px: the sidebar is the 64px icon rail.
- 1024px and up: the sidebar can expand to 256px.

## Components

- **Sidebar**: 256px, collapses to 64px with tooltips. Grouped by verb: Nouvelle tâche, Tableau de bord, Boîte de réception, then Travailler, Équipe, Contexte, Contrôler. An "N agents actifs" card and the profile sit at the bottom. Current link `aria-current="page"`.
- **Page header**: page title, grey sentence, one action on the right.
- **Section title**: title and grey sentence on one line.
- **Button**: the default variant is `action` (black). `outline` and `ghost` for the rest, `link` for inline links.
- **PixelCrab**: 20×19 grid, hue from the agent's name, optional accessory (`hat`, `paper`, `clock`, `badge`). `CrabAvatar` and the animated `Mascot` stay where they are used today.
- **Composer**: one component, "Que veux-tu confier à {agent} ?", on the dashboard and in a task thread.
- **Tabs**: links, one URL per tab.
- **Demonstration banner**: shown on every page fed by `domain/<d>/mock/` data.

## Dark theme

Not in the mockup. Derived from the same roles: warm near-black ground, cards one step lighter, tiles one more step, a light `action` button. Contrast (WCAG): muted text 6.6:1 on the ground and 5.6:1 on tiles, links 7.6:1, field strokes 3.4:1 or more on every surface they border. The ratios are checked by `src/styles.contrast.test.ts`.

## Accessibility

WCAG AA contrast in both themes, visible focus, full keyboard navigation of the sidebar, the Composer menus, tabs and the palette, `prefers-reduced-motion` respected.
