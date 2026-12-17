use crate::{
    closures::Closure,
    geometry,
    host::Host,
    model::{Pace, Point, Profile, Surface, Totals, BIKE, NO_ELEVATION, PUSH},
    overlay::{Found, Query, Seed},
    region::{digest, Region},
    snap::{self, Candidate, Policy, Position},
    Error, Result,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// The window along each leg that smooths the heights of an answer before its time and climb.
/// The grade colours of the web planner take their grade over a second window of 100 m of these heights.
const HEIGHT_WINDOW_M: f64 = 100.0;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Longitude, latitude. The order is never changed by the engine.
    pub points: Vec<[f64; 2]>,
    pub profile: String,
    #[serde(default)]
    pub pace: Pace,
    /// Interior point indices where the rider explicitly permits a reversal.
    #[serde(default)]
    pub turnarounds: Vec<usize>,
    /// Pins the first point to a leg position of an earlier answer, so a joined leg keeps its direction.
    /// A position that is not among the point's road candidates is ignored.
    #[serde(default)]
    pub start_position: Option<String>,
    /// Pins the last point in the same way.
    #[serde(default)]
    pub end_position: Option<String>,
}

/// The part of a road that a path uses, between two fractions of its length.
#[derive(Clone, Debug)]
struct Slice {
    road: u32,
    from: f64,
    to: f64,
}

/// The part of a route on one road, from `from` to `to`, fractions of the road's length. Its edges
/// end at the points after the `end` of the piece before it, up to its own `end`; each has the
/// facts of the road.
#[derive(Clone, Debug)]
pub struct Piece {
    pub road: u32,
    pub from: f64,
    pub to: f64,
    /// The index of the last point of the piece in `Route::points`.
    pub end: usize,
    pub surface: Surface,
    /// The mode of the route on the road.
    pub mode: u8,
    /// The possible closures for that mode.
    pub closures: Option<Vec<Closure>>,
    pub sac_scale: Option<u8>,
    pub mtb_scale: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct Leg {
    /// The road positions where the leg starts and ends.
    pub start: Position,
    pub end: Position,
    pub from_index: usize,
    pub to_index: usize,
    pub totals: Totals,
    pub pieces: Vec<Piece>,
}

/// Serialize a route only through `answer`, the wire shape.
#[derive(Clone, Debug)]
pub struct Route {
    pub id: String,
    pub package: String,
    pub profile: String,
    pub cost: u64,
    pub points: Vec<Point>,
    /// Cumulative moving seconds at each point.
    pub elapsed: Vec<f64>,
    pub legs: Vec<Leg>,
    pub snap_truncated: bool,
}

impl Route {
    pub fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.legs.iter().flat_map(|leg| &leg.pieces)
    }

    pub fn totals(&self) -> Totals {
        let mut totals = Totals::default();
        for leg in &self.legs {
            totals.add(&leg.totals);
        }
        totals
    }
}

#[derive(Clone, Copy)]
pub struct Control<'a> {
    pub cancelled: &'a dyn Fn() -> bool,
    pub max_queries: usize,
    /// The most points of an answer.
    pub max_points: usize,
    /// The most roads of the chosen legs of one route.
    pub max_roads: usize,
    /// The most steps of the path of one search.
    pub max_steps: usize,
}
impl Default for Control<'_> {
    fn default() -> Self {
        Self { cancelled: &|| false, max_queries: 8192, max_points: 250_000, max_roads: 250_000, max_steps: 250_000 }
    }
}

/// A leg between two candidates: a part of one road, or the path of a search.
enum Path {
    Road(Slice),
    Search(Found),
}

struct Choice {
    source: usize,
    target: usize,
    cost: u64,
    path: Path,
}

pub struct Router<H> {
    package: Region<H>,
    /// Snaps by point and profile.
    snaps: VecDeque<(i32, i32, String, snap::Candidates)>,
}

impl<H: Host> Router<H> {
    pub fn package(&self) -> &Region<H> {
        &self.package
    }

    pub fn new(package: Region<H>) -> Self {
        Self { package, snaps: VecDeque::new() }
    }

    /// The cost of a route with `metric`, or none when the metric excludes one of its roads or turns:
    /// the cost of its pieces and of the turns of each leg between its start road, the roads of its
    /// pieces and its end road. With the profile of the route, it is the cost of the route.
    pub fn cost(&self, route: &Route, metric: &str) -> Result<Option<u64>> {
        let mut cost = 0u64;
        for leg in &route.legs {
            for piece in &leg.pieces {
                let endpoint = self.package.endpoint(metric, piece.road)?;
                let Some(curve) = endpoint.cost.as_ref() else {
                    return Ok(None);
                };
                let part = curve.prefix(piece.to).map_err(Error::InvalidData)?
                    - curve.prefix(piece.from).map_err(Error::InvalidData)?;
                cost = cost.checked_add(part).ok_or(Error::Limit)?;
            }
            // A leg turns off its start road and onto its end road only at a node. Where its line
            // begins or ends inside another road, the line turned back at the point (`trim`).
            let first = leg.pieces.first().is_none_or(|piece| piece.from == 0.0);
            let last = leg.pieces.last().is_none_or(|piece| piece.to == 1.0);
            let mut roads: Vec<u32> = first
                .then_some(leg.start.road)
                .into_iter()
                .chain(leg.pieces.iter().map(|piece| piece.road))
                .chain(last.then_some(leg.end.road))
                .collect();
            roads.dedup();
            for pair in roads.windows(2) {
                let endpoint = self.package.endpoint(metric, pair[1])?;
                let Some(turn) = endpoint.departures.iter().find(|d| d.state == pair[0]) else {
                    return Ok(None);
                };
                cost = cost.checked_add(turn.penalty).ok_or(Error::Limit)?;
            }
        }
        Ok(Some(cost))
    }

    /// Snapping attaches only to roads in a large connected part of the profile's graph, so a leg
    /// without a path means the points are truly disconnected and the client plans around it.
    pub fn route(&mut self, request: &Request, control: &Control<'_>) -> Result<Route> {
        if !(2..=64).contains(&request.points.len()) {
            return Err(Error::InvalidRequest("Use 2 to 64 ordered points".into()));
        }
        if request.turnarounds.iter().any(|&i| i == 0 || i >= request.points.len() - 1) {
            return Err(Error::InvalidRequest("A turnaround must name an interior point".into()));
        }
        request.pace.validate().map_err(Error::InvalidRequest)?;
        let profile = self.package.profile(&request.profile)?.clone();
        let mut queries = 0usize;
        let bounds = self.package.bounds();
        let mut candidates = Vec::new();
        // The candidates of each point before a pin keeps one: the line may turn back onto another.
        let mut unpinned = Vec::new();
        let mut truncated = false;
        for (index, &[lon, lat]) in request.points.iter().enumerate() {
            if (control.cancelled)() {
                return Err(Error::Cancelled);
            }
            if !lon.is_finite()
                || !lat.is_finite()
                || !(-180.0..=180.0).contains(&lon)
                || !(-85.0..=85.0).contains(&lat)
            {
                return Err(Error::InvalidRequest("Invalid longitude or latitude".into()));
            }
            if lon < bounds[0] || lon > bounds[2] || lat < bounds[1] || lat > bounds[3] {
                return Err(Error::MissingRegion(format!("Point {index} is outside {}", self.package.region())));
            }
            let point =
                Point { lat: (lat * 1e6).round() as i32, lon: (lon * 1e6).round() as i32, elevation: NO_ELEVATION };
            let mut found = if let Some((.., found)) = self
                .snaps
                .iter()
                .find(|(lat, lon, metric, _)| *lat == point.lat && *lon == point.lon && metric == &request.profile)
            {
                found.clone()
            } else {
                let mut found = self.package.snap(point, &request.profile, Policy::default())?;
                if found.retained.is_empty() {
                    let far = Policy { radius_m: snap::REACH_M, ..Policy::default() };
                    found = self.package.snap(point, &request.profile, far)?;
                }
                if self.snaps.len() == 32 {
                    self.snaps.pop_front();
                }
                self.snaps.push_back((point.lat, point.lon, request.profile.clone(), found.clone()));
                found
            };
            let pin = match index {
                0 => request.start_position.as_ref(),
                last if last + 1 == request.points.len() => request.end_position.as_ref(),
                _ => None,
            };
            unpinned.push(found.retained.clone());
            if let Some(pinned) = pin.and_then(|pin| found.retained.iter().find(|c| c.position.id() == *pin)) {
                found.retained = vec![pinned.clone()];
            }
            truncated |= found.truncated;
            if found.retained.is_empty() {
                return Err(Error::NoSnap(index));
            }
            candidates.push(found.retained);
        }
        // A candidate is shared by both adjacent legs. The dynamic program preserves its direction.
        let mut costs = vec![0u64; candidates[0].len()];
        let mut stages = Vec::<Vec<Option<(usize, usize, Path)>>>::new();
        for (stage_index, pair) in candidates.windows(2).enumerate() {
            let mut next = vec![u64::MAX; pair[1].len()];
            let mut paths: Vec<_> = pair[1].iter().map(|_| None).collect();
            let previous: Vec<_> = pair[0]
                .iter()
                .enumerate()
                .map(|(i, from)| {
                    if request.turnarounds.contains(&stage_index) {
                        pair[0]
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| {
                                c.projected.lat == from.projected.lat && c.projected.lon == from.projected.lon
                            })
                            .min_by_key(|(index, _)| costs[*index])
                            .map(|(index, _)| index)
                            .unwrap_or(i)
                    } else {
                        i
                    }
                })
                .collect();
            let starts: Vec<_> = pair[0]
                .iter()
                .enumerate()
                .filter(|(i, _)| costs[previous[*i]] != u64::MAX)
                .map(|(i, from)| (i, from, costs[previous[i]]))
                .collect();
            // The last leg needs only its best end. An inner leg needs the best cost to each
            // candidate of the next point, so each is one query.
            let ends: Vec<Vec<(usize, &Candidate)>> = if stage_index + 2 == candidates.len() {
                vec![pair[1].iter().enumerate().collect()]
            } else {
                pair[1].iter().enumerate().map(|end| vec![end]).collect()
            };
            for ends in ends {
                queries += 1;
                if queries > control.max_queries {
                    return Err(Error::Limit);
                }
                if let Some(found) = self.leg_batch(&request.profile, &starts, &ends, control)? {
                    let j = found.target;
                    if found.cost < next[j] {
                        next[j] = found.cost;
                        paths[j] = Some((previous[found.source], found.source, found.path));
                    }
                }
            }
            if next.iter().all(|&cost| cost == u64::MAX) {
                return Err(Error::NoPath(stage_index));
            }
            costs = next;
            stages.push(paths);
        }
        let (mut selected, &cost) = costs
            .iter()
            .enumerate()
            .min_by_key(|(_, cost)| *cost)
            .ok_or(Error::NoPath(stages.len().saturating_sub(1)))?;
        // Each leg departs from its start candidate and arrives at the candidate that the next leg
        // continues from; they differ only at a turnaround.
        let mut chosen = Vec::new();
        for (index, stage) in stages.into_iter().enumerate().rev() {
            let end = &candidates[index + 1][selected];
            let (previous, source, path) = stage.into_iter().nth(selected).flatten().ok_or(Error::NoPath(index))?;
            chosen.push((&candidates[index][source], end, path));
            selected = previous;
        }
        chosen.reverse();
        // Only the legs that the program chose are unpacked into their roads.
        let found: Vec<&Found> = chosen
            .iter()
            .filter_map(|(.., path)| if let Path::Search(found) = path { Some(found) } else { None })
            .collect();
        let mut unpacked = self.package.unpack(&request.profile, &found, control)?.into_iter();
        let mut paths = Vec::with_capacity(chosen.len());
        // The road positions of point `k` at the place where `candidate` attaches it.
        let here = |k: usize, candidate: &Candidate| -> Vec<Position> {
            let at = candidate.projected;
            unpinned[k]
                .iter()
                .filter(|c| (c.projected.lat, c.projected.lon) == (at.lat, at.lon))
                .map(|c| c.position)
                .collect()
        };
        let mut trimmed = false;
        for (k, &(start, end, ref path)) in chosen.iter().enumerate() {
            let mut slices = match path {
                Path::Road(slice) => vec![slice.clone()],
                Path::Search(_) => {
                    let roads = unpacked.next().ok_or_else(|| Error::InvalidData("A leg without its roads".into()))?;
                    let mut slices: Vec<_> = roads.into_iter().map(|road| Slice { road, from: 0.0, to: 1.0 }).collect();
                    if let Some(first) = slices.first_mut() {
                        first.from = start.position.fraction;
                    }
                    slices.push(Slice { road: end.position.road, from: 0.0, to: end.position.fraction });
                    slices.retain(|slice| slice.from < slice.to);
                    slices
                }
            };
            trimmed |= trim(&mut slices, &here(k, start), &here(k + 1, end));
            paths.push((start, end.position, slices));
        }
        let (points, elapsed, legs) = self.line(request, &profile, control, &paths)?;
        let mut identity = request.profile.as_bytes().to_vec();
        identity.push(0);
        for point in &points {
            identity.extend(point.lon.to_le_bytes());
            identity.extend(point.lat.to_le_bytes());
        }
        let mut route = Route {
            id: digest(&identity),
            package: self.package.identity().to_owned(),
            profile: request.profile.clone(),
            cost,
            points,
            elapsed,
            legs,
            snap_truncated: truncated,
        };
        // The program costed the way past the point and back that `trim` cut.
        if trimmed {
            route.cost =
                self.cost(&route, &request.profile)?.ok_or_else(|| Error::InvalidData("An excluded road".into()))?;
        }
        Ok(route)
    }

    /// The points, moving seconds and legs of the chosen paths. Each path is a leg from its start
    /// candidate to its end position.
    fn line(
        &self,
        request: &Request,
        profile: &Profile,
        control: &Control<'_>,
        paths: &[(&Candidate, Position, Vec<Slice>)],
    ) -> Result<(Vec<Point>, Vec<f64>, Vec<Leg>)> {
        let roads: Vec<u32> = paths.iter().flat_map(|(_, _, slices)| slices.iter().map(|slice| slice.road)).collect();
        self.package.announce(&roads);
        let mut points: Vec<Point> = Vec::new();
        // The leg and the walking pace of the step into each point after the first.
        let mut steps: Vec<(usize, bool)> = Vec::new();
        let mut legs = Vec::with_capacity(paths.len());
        for &(start, end, ref roads) in paths {
            let from_index = points.len().saturating_sub(1);
            let mut totals = Totals::default();
            let mut pieces = Vec::with_capacity(roads.len());
            for slice in roads {
                if (control.cancelled)() {
                    return Err(Error::Cancelled);
                }
                let (shape, total, mut piece) = self.package.with_road(slice.road, |road| {
                    let along = geometry::cumulative(&road.shape);
                    let total = along[along.len() - 1];
                    let piece = Piece {
                        road: slice.road,
                        from: slice.from,
                        to: slice.to,
                        end: 0,
                        surface: road.surface,
                        mode: profile.mode(road),
                        closures: None,
                        sac_scale: road.hiking_difficulty,
                        mtb_scale: road.mtb_scale(),
                    };
                    (geometry::cut(&road.shape, &along, slice.from * total, slice.to * total), total, piece)
                })?;
                piece.closures = self.package.closing(slice.road, piece.mode)?;
                let length = (total * (slice.to - slice.from)).round() as u64;
                totals.distance_m += length;
                totals.surface_m[piece.surface as usize] += length;
                if piece.mode == PUSH {
                    totals.pushing_m += length;
                }
                if shape.iter().any(|p| p.elevation == NO_ELEVATION) {
                    totals.unknown_elevation_m += length;
                }
                for point in shape {
                    if points.last().is_some_and(|p| p.lat == point.lat && p.lon == point.lon) {
                        continue;
                    }
                    if points.len() >= control.max_points {
                        return Err(Error::Limit);
                    }
                    if !points.is_empty() {
                        steps.push((legs.len(), piece.mode != BIKE));
                    }
                    points.push(point);
                }
                piece.end = points.len() - 1;
                pieces.push(piece);
            }
            legs.push(Leg {
                start: start.position,
                end,
                from_index,
                to_index: points.len().saturating_sub(1),
                totals,
                pieces,
            });
        }
        if points.is_empty() {
            points.push(paths[0].0.projected);
        }
        // Each leg on its own, so a leg that a client keeps from an earlier answer keeps its figures.
        // A request point ends one leg and starts the next, and keeps its height in both.
        for leg in &legs {
            geometry::smooth_heights(&mut points[leg.from_index..=leg.to_index], HEIGHT_WINDOW_M);
        }
        let mut elapsed = Vec::with_capacity(points.len());
        elapsed.push(0.0);
        // Climb rounds once per leg, so the sub-metre rises of short steps add up.
        let mut climbs = vec![(0.0f64, 0.0f64); legs.len()];
        for (pair, &(leg, walking)) in points.windows(2).zip(&steps) {
            let (before, point) = (pair[0], pair[1]);
            let step = request.pace.segment_seconds(before, point, walking, profile.mtb_pace);
            elapsed.push(elapsed[elapsed.len() - 1] + step);
            legs[leg].totals.seconds += step;
            if before.elevation != NO_ELEVATION && point.elevation != NO_ELEVATION {
                let rise = point.elevation as f64 - before.elevation as f64;
                climbs[leg].0 += rise.max(0.0);
                climbs[leg].1 += (-rise).max(0.0);
            }
        }
        for (leg, (ascent, descent)) in legs.iter_mut().zip(climbs) {
            leg.totals.ascent_m = ascent.round() as u64;
            leg.totals.descent_m = descent.round() as u64;
        }
        Ok((points, elapsed, legs))
    }

    fn leg_batch(
        &mut self,
        metric: &str,
        sources: &[(usize, &Candidate, u64)],
        targets: &[(usize, &Candidate)],
        control: &Control<'_>,
    ) -> Result<Option<Choice>> {
        if (control.cancelled)() {
            return Err(Error::Cancelled);
        }
        let mut starts = Vec::new();
        let mut source_prefixes = Vec::new();
        for &(index, from, prior) in sources {
            let e = self.package.endpoint(metric, from.position.road)?;
            let cost = e.cost.ok_or_else(|| Error::InvalidData("Excluded source attachment".into()))?;
            let prefix = cost.prefix(from.position.fraction).map_err(Error::InvalidData)?;
            let remaining =
                cost.total().checked_sub(prefix).ok_or_else(|| Error::InvalidData("Invalid source cost".into()))?;
            source_prefixes.push(prefix);
            starts.push(Seed {
                node: from.position.road,
                cost: prior.checked_add(remaining).ok_or(Error::Limit)?,
                choice: u8::try_from(index).map_err(|_| Error::Limit)?,
            });
        }
        let mut ends = Vec::new();
        let mut end_targets = Vec::new();
        let mut best: Option<Choice> = None;
        for (target, &(index, to)) in targets.iter().enumerate() {
            let e = self.package.endpoint(metric, to.position.road)?;
            let cost = e.cost.ok_or_else(|| Error::InvalidData("Excluded target attachment".into()))?;
            let prefix = cost.prefix(to.position.fraction).map_err(Error::InvalidData)?;
            for d in e.departures {
                ends.push(Seed {
                    node: d.state,
                    cost: prefix.checked_add(d.penalty).ok_or(Error::Limit)?,
                    choice: u8::try_from(index).map_err(|_| Error::Limit)?,
                });
                end_targets.push(target);
            }
            for (source, &(source_index, from, prior)) in sources.iter().enumerate() {
                if from.position.road == to.position.road && from.position.fraction <= to.position.fraction {
                    let cost = prefix
                        .checked_sub(source_prefixes[source])
                        .ok_or_else(|| Error::InvalidData("Invalid partial road costs".into()))?;
                    let total = prior.checked_add(cost).ok_or(Error::Limit)?;
                    if best.as_ref().is_none_or(|b| (total, index, source_index) < (b.cost, b.target, b.source)) {
                        let slice =
                            Slice { road: to.position.road, from: from.position.fraction, to: to.position.fraction };
                        best =
                            Some(Choice { source: source_index, target: index, cost: total, path: Path::Road(slice) });
                    }
                }
            }
        }
        let query = Query {
            starts: &starts,
            ends: &ends,
            ceiling: best.as_ref().map_or(u64::MAX, |b| b.cost),
            max_steps: control.max_steps,
            cancelled: control.cancelled,
        };
        let found = self.package.search(metric, query)?;
        if let Some(found) = found {
            let (source, target) = (sources[found.source].0, targets[end_targets[found.target]].0);
            if best.as_ref().is_none_or(|b| (found.cost, target, source) < (b.cost, b.target, b.source)) {
                best = Some(Choice { source, target, cost: found.cost, path: Path::Search(found) });
            }
        }
        Ok(best)
    }
}

/// Cuts from `slices` where they ride past their start or end point and come back over it, so that
/// the line turns back at the point. `starts` and `ends` are the road positions at the two points:
/// a point keeps its direction, unless the way on in it comes back over the point. Whether it cut.
fn trim(slices: &mut Vec<Slice>, starts: &[Position], ends: &[Position]) -> bool {
    let over = |slice: &Slice, at: &[Position]| {
        at.iter().find(|p| p.road == slice.road && slice.from < p.fraction && p.fraction < slice.to).map(|p| p.fraction)
    };
    let mut cut = false;
    if let Some((k, fraction)) = slices.iter().enumerate().rev().find_map(|(k, s)| Some((k, over(s, starts)?))) {
        slices.drain(..k);
        slices[0].from = fraction;
        cut = true;
    }
    if let Some((k, fraction)) = slices.iter().enumerate().find_map(|(k, s)| Some((k, over(s, ends)?))) {
        slices.truncate(k + 1);
        slices[k].to = fraction;
        cut = true;
    }
    cut
}
