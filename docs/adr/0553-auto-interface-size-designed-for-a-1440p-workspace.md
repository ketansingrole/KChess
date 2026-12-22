# 0553. Auto interface size is 100% up to a 1440p-sized workspace, then the step that keeps the interface's share of the screen

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Interface size scales the whole window together, like a browser's page zoom, through the window
zoom KChess adds to GPUI (`vendor/gpui/KCHESS-PATCH.md`). Its setting is the view preference
`kchess:interface-zoom`, kept by the core: Auto when none is kept, or one of the steps in
`PERCENTS`. Auto has to pick a step for a display on its own. A 100% interface is designed for a
1440p-sized workspace: 2560×1360 of the display's own points. On a larger display the same
interface would take a smaller share of the screen. The work area a display reports is its size less the taskbar or dock, so a
taskbar along the long side shortens the side that sets the ratio by a few percent.

## Decision
`auto_percent` measures the work area's long and short sides against the design workspace
(`DESIGN_WORKSPACE_LONG_SIDE`, `DESIGN_WORKSPACE_SHORT_SIDE`), takes the smaller ratio, never
less than 100%, multiplies it by the system's text size (ADR [0213](0213-auto-interface-size-follows-system-text-size.md)) and picks the largest step at
or above 100% within `TASKBAR_SLACK_PERCENT` (3 percentage points) of that. Auto never picks a
step below 100%. ⌘+ and ⌘− (`ZoomIn`, `ZoomOut`, `step_window`) move one step from the size in
effect; ⌘0 returns to Auto.

## Consequences
A display smaller than the design workspace still gets 100%; only the steps above 100% are
chosen by Auto. A change to the design workspace or the slack moves the step Auto picks on
common displays, which the tests `auto_grows_with_the_systems_text_size` and
`auto_never_asks_for_more_than_fits` pin.

## Where
- `crates/kchess-ui-nav/src/interface_zoom.rs`: `auto_percent`, `DESIGN_WORKSPACE_LONG_SIDE`, `DESIGN_WORKSPACE_SHORT_SIDE`, `TASKBAR_SLACK_PERCENT`, `PERCENTS`, `step_window`
