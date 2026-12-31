---
title: Trips and rides
description: How a rider plans a multi-day trip in the web planner, rides it day by day on the device, and keeps the rides on the phone.
---

# Trips and rides

A trip is a ride of several days. The rider plans it in the web planner, rides it day by day on
the device, and keeps the rides on the phone. Three rules shape the design:

- **A trip is one line.** It has day ends on it. Trip progress is a position on that line.
- **The device stays simple.** It receives one ordinary route per day.
- **The phone is the library.** It keeps every ride. The device copy of a ride never changes.

The contracts are the trip object (§7.7) and the ride footer (§7.2) in the
[BLE interface spec](src:specs/ble-interface.md), the route format with its bike-type
table in [OBCR](src:specs/obcr-route.md), and the device's trip progress record in the
[ride-archive Metadata](src:specs/ride-archive-metadata.md).

## One line in the plan, day routes on the device

In the planner, a trip is one line with day ends on it, not a folder of separate routes. The
line and the day ends come from the trip's plan ([planner plan](src:specs/planner-plan.md)).

The device does not know this line. At upload, the web planner cuts the line at the
day ends into one route per day. Each day route has the trip's bike type and a name such as "Day 2
Ulrichen". Then it writes a trip object that lists the day routes in ride order. The
navigator on the device sees only ordinary routes, so every route feature works on a trip day
without extra code. It sends only the changed day routes, and the trip object last, so an
interrupted upload never leaves a trip that points at nothing.

## A trip from a signed trail

In Explore, open a long trail and drag the two handles to the first and last stages you want to ride.
Reverse the direction with the arrows. On a loop, tap the stage where you want to start.
**Plan these stages** opens one riding day per stage, with a fixed night at each known stage end.
Moving a night keeps the route through its original stage end. The two days beside the moved night
lose their stage labels. On a trail with unnumbered sections, **Plan this route** lets the planner
estimate the number of days.

## Planning a trip

### Days in the planner

In the web planner, one row above the stops holds the route shape, the day count and the start
date. "There and back" returns the route through the same points, so the rider plans only the way
out. "+" makes a route a multi-day trip, and "−" from the lowest count undoes it. With a start date,
each day shows its date. The stay kinds are in the route preferences.
In the list, a day is a card. Its number has the colour of its line on the
map. The card shows where the day starts and ends, its distance, climb and riding time, its elevation
profile, and below them its night. The elevation profile is the timeline: days by colour and
night markers. From 15 riding days, a strip of all days frames one week: the list, profile, map and
town search show only that week; the map draws the other days thin and grey. A trip has at most 64
riding days. Above 32, the device gets two trips: "Alps 1/2" and "Alps 2/2".

A guessed day count is grey and dotted; a set one is dark. The planner guesses the day count from
the riding time at the plan's pace. After each route or pace change, it guesses the count and the
suggested nights again. Pinned nights and a set count stay. When the guess has fewer nights,
what the rider set on a lost night goes with it; Undo brings it back.

"Choose" or "Change" on a night, or its profile marker, opens the night between the cards of its
two days. Its stops are in route order: towns, and places on their own. The two cards show the
days as they become with the stop under the pointer, so the rider compares before a click. A stop
opens in place, and one button ends the day in the town or at a place selected in it. "All days" or
Escape goes back one level. The town moves the night, as does a drag of the day end. A campsite or
a hotel keeps it. A kept night is a place, with a filled marker. A moved night is a point on the
route, with a dotted marker. "Let the planner choose" makes the night a suggestion again. "Join
with next day" on a night makes its two days one; a kept night there stays on the route as a
point that shapes it. "Split day" on an open day adds a moved night halfway through its riding
time. The days after count on, and the planner suggests the free nights again. The night
sets other kinds for itself only. A night of one kind only (campsites or huts) ends at a
place of that kind. Other nights end in the town, as "Sleep near Ulrichen", because the planner
cannot pick a hotel in the rider's price range.

The plan stores which values the rider set ([planner plan](src:specs/planner-plan.md)).

### Save and copies

The planner stores a route at "Save"; the first save asks for its name. Until then, changes stay
in the browser as a draft. Before another route opens, the planner asks to save or discard
them.

### Transfers

A day end is a transfer when the next day starts more than 200 m from it: the rider takes a train,
a bus or a ferry. The device derives this from the two day routes. The trip object
has no field for it. 200 m is also the distance at which the device's START RIDE asks how to get
to the start, so that prompt covers the way to the next start.

### Dates, bike type and estimates

A trip can have a start date. Dates follow the rides: when the rider rides Day 2 on Wednesday and
not on Tuesday, Day 3 shows Thursday.

Each day route carries the trip's bike type. The device's estimate comes from
one table for each bike type. The web planner times each bike type at its own flat speed and the
plan's pace, so its time can differ.

## Riding a trip on the device

### The next day

The device keeps one progress record per trip. It writes the record when the rider finishes a ride
on a trip day: where the ride stopped on the line, the last finished day, and the date of each
finish. The record never crosses the wire, and a re-upload of the same trip keeps it. A ride that
starts on a trip day also makes that trip the active trip.

The next day is the day after the last finished day, or the day of the last position when that is
later. The route list shows the trip as one row ("Day 2 next · 3 days", then "Done · 3 days").
The start card shows the bike type, Start ride and a row for the active trip's next day, such as
"Day 3 Brig", with "Show route" and its distance. That row opens the day's route detail. After an
early stop, the row first builds the joined route.

### Stopping early

When the rider finishes 20 km before the end of Day 2, Day 3 is next. The device then builds the
next day itself. It joins the rest of Day 2 to Day 3 on the main line, skipping the spur to the missed overnight stop. It uses the same splice code as detours and visits
([`splice.rs`](src:firmware/obc-route/src/splice.rs)), so the navigator receives an ordinary route.

<figure class="fig">
<div class="diagram-scroll" role="region" aria-label="Diagram; scroll horizontally to see all content" tabindex="0" style="--diagram-width: 720px">
<img src="../../assets/diagrams/software-trips-01.svg" alt="A trip line with three days and two day ends. The rider rides all of Day 1 and stops early on Day 2. The next route on the device starts at the early stop, runs through the rest of Day 2 and continues through all of Day 3. It is one ordinary route." data-inline-svg>
</div>
<div class="diagram-hint" aria-hidden="true">Scroll horizontally to see the full diagram.</div>
<figcaption>The device makes one ordinary route from the early stop to the end of Day 3. The next day loads as planned after a transfer or when the rider reaches the last 500 m before the day route leaves the main line.</figcaption>
</figure>

The device does not load one long route with a window on it: every consumer of a route total
would then have to know the window.

When the rider keeps riding past the day end onto Day 3's route and finishes there, the position
moves onto Day 3. Day 3 is next and loads as it is. When a ride on "rest of Day 2 plus Day 3" ends
before it reaches Day 3, it finishes Day 2, and Day 3 stays next. Across a transfer the device
never joins two days: the next day loads as it is.

### Arriving at the end

The arrival view appears only when the rider reaches the end of the loaded route during a
recording. It offers three rows:

- **Finish ride** saves today. It is a hold, as on the Paused page.
- **Ride on: Day N** loads the next day's route while the recording continues. It shows only on a
  trip day with a next day and no transfer between them.
- **Keep riding** closes the view. The route stays loaded, and the view does not come back for it.

The view waits for a riding page with nothing over it, so it never covers a gesture or a menu. It
closes by itself when the rider rides on past the end.

### Day done and trip done

After Finish on a trip day, the device shows a card in place of Home. **DAY N DONE** shows today's
ledger, then TOMORROW with the next day's name, distance, climb and estimate. A second page shows
tomorrow's profile. After an early stop, tomorrow is the rest of Day 2 and Day 3, as the start
card loads it. After the last day, **TRIP DONE** shows today's ledger, the trip name, the day count
and the totals of the trip's rides.

The opt-in data field **Trip to go** (in the data-field editor) shows the rest
of the loaded day plus the routes of the later days, without transfers.

Each ride records its trip key, its day, the trip name and the bike type in its footer. So the
device and the phone group the rides of a trip without dates, and the device's ride list shows
them in a trip folder.

## The rides on the phone

After a sync, the phone holds the rides and keeps each one as it came. Home shows the latest ride,
and its statistics show the longest trip among the bests of a year.
