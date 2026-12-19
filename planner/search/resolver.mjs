import {localities} from './local-query.mjs';
import {
  search,
  servesCuisine,
  distance,
  around,
  routePositions,
  distinct,
  rank,
  norm,
  centre,
} from './web/engine.mjs';
import {
  planKm,
  at,
  slice,
  dayRange,
  dayNumber,
  alongRange,
  boxes,
  hoursAt,
  crossesView,
  kmQuantity,
} from './web/geography.mjs';
import { routeResults } from './web/route-results.mjs';
import { dayHalfLabel, partOf } from './web/sections.mjs';
import contract from './query/contract.json' with { type: 'json' };
import places from './place-kinds.json' with { type: 'json' };

const routeKm = new Map(Object.values(places.categories).flatMap(({ kinds, routeM }) =>
  Object.keys(kinds).map(kind => [kind, routeM / 1000])));
const hikingKm = new Map([[.25, .1], [.5, .25], [1.5, .75]]);
const endpointKm = 1;
const isSection = where => where.section || where.part === 'middle';

/** The kind whose places a cuisine kind filters, or the kind itself. */
export const baseKind = (k) => (Object.hasOwn(contract.cuisines, k) ? contract.cuisines[k] : k);
/** The search-data kinds of `what`. A cuisine kind finds places of its kind that serve it. */
function placeKinds(what, cuisine) {
  return {
    kinds: [...new Set(what.flatMap((k) => contract.kinds[baseKind(k)].data))],
    cuisine: cuisine || what.find((k) => baseKind(k) !== k),
  };
}
const label = (value) => value.replaceAll('_', ' ');
const pointResult = (coordinate, name, extra = {}) => ({
  coordinate,
  label: name,
  ...extra,
});
function lineOf(context) {
  const line = context.plan?.coordinates;
  if (!line || line.length < 2) throw new Error('Add a route first.');
  return line;
}
function planRange(context) {
  lineOf(context);
  return [0, planKm(context).at(-1)];
}
function dayDate(day, context) {
  if (!context.startDate)
    throw new Error(
      'Set the trip start date to filter opening hours on a trip day.',
    );
  const n = dayNumber(day, context);
  dayRange(n, context);
  const date = new Date(`${context.startDate}T12:00:00Z`);
  date.setUTCDate(date.getUTCDate() + n - 1);
  return date.toISOString().slice(0, 10);
}

export function resolvePoint(db, point, context, focus = centre(context.view), locality = false) {
  if (point.name) {
    let found = point.source
      ? db.rows({sql:'SELECT p.* FROM {c}.places p WHERE p.source=?',params:[point.source],limit:1})
      : locality ? localities(db, point.name, focus) : [];
    if (!point.source && !found.length) found = search(db, {
      q: point.name,
      name: point.name,
      view: around(focus, 10),
    }).results;
    if (!found.length)
      throw new Error(`Could not locate “${point.name}”. Try a more specific name.`);
    const p = found[0];
    return pointResult([p.lon, p.lat], p.name, {
      source: p.source,
      kind: p.kind,
      precision: p.precision ?? 'place',
      detail: [p.city, p.precision === 'street' ? 'Street location only' : '']
        .filter(Boolean)
        .join(' · '),
      alternatives: found
        .slice(1, 4)
        .map((p) => pointResult([p.lon, p.lat], p.name, { source: p.source })),
    });
  }
  if (point.kind) {
    const { kinds, cuisine } = placeKinds([point.kind]);
    const rows = categoryRows(db, kinds, around(focus, 25), focus, cuisine ? undefined : 1);
    const p = cuisine ? rows.find((p) => servesCuisine(p, cuisine)) : rows[0];
    if (!p || distance([p.lon, p.lat], focus) > 25)
      throw new Error(
        `No mapped ${label(point.kind)} within 25 km of this point.`,
      );
    return pointResult([p.lon, p.lat], p.name, {
      source: p.source,
      kind: p.kind,
    });
  }
  if (point.here) {
    if (!context.here) throw Object.assign(new Error('Set your location to use “here”.'), { code: 'location' });
    return pointResult(context.here, 'Your location');
  }
  const line = lineOf(context),
    ds = planKm(context),
    total = ds.at(-1);
  if (point.plan)
    return pointResult(
      point.plan === 'start' ? line[0] : line.at(-1),
      `Route ${point.plan}`,
      { along: point.plan === 'start' ? 0 : total },
    );
  if (point.day) {
    const [a, b] = dayRange(point.day, context),
      km =
        point.part === 'start' ? a : point.part === 'middle' ? (a + b) / 2 : b;
    return pointResult(
      at(line, km, ds),
      `Day ${dayNumber(point.day, context)} ${point.part || 'end'}`,
      { along: km },
    );
  }
  if (point.along) {
    const [km] = alongRange(point.along, [0, total], context);
    return pointResult(at(line, km, ds), `${km.toFixed(1)} km`, { along: km });
  }
  throw new Error('Choose a point.');
}

function scope(db, request, context) {
  const radius = request.radius?.value,
    w = request.where || context.pointing || { scope: radius !== undefined && request.type === 'places' ? 'here' : 'view' },
    ds = planKm(context);
  let dayStart = null,
    range = null,
    radial = null,
    line = null,
    focus = centre(context.view),
    bounds = [context.view],
    endpoint,
    anchor,
    area = 'In this map view';
  if (
    radius !== undefined &&
    (!w.scope || w.scope === 'view') &&
    !w.day &&
    !w.along &&
    !w.near &&
    !w.before &&
    !w.after
  ) {
    radial = radius;
    bounds = [around(focus, radius)];
    area = `Within ${radius} km of the map centre`;
  }
  if (w.anchor) {
    focus = w.anchor;
    radial = radius ?? 3;
    bounds = [around(focus, radial)];
    area = `Within ${radial} km of the selected point`;
  }
  if (w.scope === 'here') {
    if (!context.here) throw Object.assign(new Error('Set your location to search near you.'), { code: 'location' });
    focus = context.here;
    radial = radius ?? 5;
    bounds = [around(focus, radial)];
    area = `Within ${radial} km of your location`;
  }
  if (w.scope === 'route' || w.day || w.along || w.before || w.after) {
    line = lineOf(context);
    if (w.part && w.day === 'every') throw new Error('Choose a single day for this section.');
    const day = w.day && w.day !== 'every' ? dayNumber(w.day, context) : undefined;
    range = day !== undefined ? dayRange(day, context) : planRange(context);
    area = day !== undefined ? `Along Day ${day}` : 'Along the route';
    if (w.day && range[0] > 0) dayStart = range[0];
    if (w.along) {
      range = alongRange(w.along, range, context);
      area = `Route km ${range[0].toFixed(1)}–${range[1].toFixed(1)}`;
    }
    const project = (w.before || w.after) && routePositions(line, ds, range);
    for (const key of ['before', 'after'])
      if (w[key]) {
        const p = resolvePoint(
          db,
          w[key],
          context,
          at(line, range[key === 'after' ? 0 : 1], ds),
        );
        const position = p.along === undefined ? project(p.coordinate) : p;
        if (position.distance > 5)
          throw new Error(`“${p.label}” is more than 5 km from the route.`);
        range[key === 'after' ? 0 : 1] =
          key === 'after'
            ? Math.max(range[0], position.along)
            : Math.min(range[1], position.along);
        area = dayHalfLabel(w) ?? `${area} ${key} ${p.label}`;
      }
    if (range[0] > range[1])
      throw new Error('The requested points are in the opposite route order.');
    const section = w.part && (isSection(w) || request.type === 'stretches' || request.type === 'split' || request.every);
    if (section) {
      range = partOf(range, w.part);
      const base = day ? `Day ${day} ${w.part} ·` : 'Route';
      area = `${base} km ${range[0].toFixed(1)}–${range[1].toFixed(1)}`;
    }
    if ((w.part && !section) || range[0] === range[1]) {
      const km = w.part === 'start' ? range[0] : range[1];
      focus = at(line, km, ds);
      radial = radius ?? (w.part ? endpointKm : 3);
      bounds = [around(focus, radial)];
      line = null;
      if (w.part) endpoint = {coordinate: focus, radius: radial};
      const mark = w.part && !w.along && !w.before && !w.after
        ? `${day ? `Day ${day}` : 'the route'} ${w.part}` : `km ${km.toFixed(1)}`;
      area = `Within ${radial} km of ${mark}`;
    } else {
      line = slice(line, ...range, ds);
      focus = request.type === 'add_point' && section ? at(context.plan.coordinates, (range[0] + range[1]) / 2, ds) : line[0];
    }
  }
  if (w.near?.length) {
    const points = w.near.map((p) => resolvePoint(db, p, context, focus, w.near.length === 1));
    if (points.length === 1) {
      anchor = points[0];
      focus = anchor.coordinate;
      const point = w.near[0], end = point.plan || (point.day && point.part !== 'middle');
      radial = radius ?? (end ? endpointKm : 5);
      endpoint = end ? {coordinate: focus, radius: radial} : undefined;
      bounds = [around(focus, radial)];
      area = `Within ${radial} km of ${points[0].label}`;
    } else {
      const route = lineOf(context),
        position = routePositions(route, ds, range),
        positions = points.map((p) => p.along === undefined ? position(p.coordinate) : p);
      if (positions.some((p) => p.distance > 5))
        throw new Error('Both points must be within 5 km of the route.');
      const nearRange = positions.map((p) => p.along).sort((a, b) => a - b);
      range = range
        ? [Math.max(range[0], nearRange[0]), Math.min(range[1], nearRange[1])]
        : nearRange;
      if (range[0] > range[1]) throw new Error('These areas do not overlap.');
      line = slice(route, ...range, ds);
      area = `Between ${points[0].label} and ${points[1].label}`;
    }
  }
  return { w, range, dayStart, line, radial, focus, bounds, area, anchor, endpoint };
}

function categoryRows(db, kinds, bounds, focus, limit = 2001) {
  const x = focus[0],
    y = focus[1],
    cos = Math.cos((y * Math.PI) / 180) ** 2;
  return db.places([{
    sql: `SELECT p.id,(p.lon-?)*(p.lon-?)*?+(p.lat-?)*(p.lat-?) AS _distance,p.source
    FROM {c}.spatial s JOIN {c}.place_records p ON p.id=s.id
    WHERE s.east>=? AND s.north>=? AND s.west<=? AND s.south<=?
    AND p.kind IN (${kinds.map(() => '?').join(',')})`,
    params: [x, x, cos, y, y, ...bounds, ...kinds],
    order: ['_distance', 'source'],
    limit,
    bounds,
  }]);
}
/** The steps in km by which an empty search area widens. */
const WIDEN_KM = [5, 15, 50];
// `all` adds every sorted match with its route position for internal callers.
export function findPlaces(db, request, context, { all = false } = {}) {
  const where = request.where || context.pointing;
  if (where?.day === 'every' && where.part) {
    const days = context.plan?.days?.filter((d) => !d.rest) || [];
    if (!days.length) throw new Error('Add a trip first.');
    const answers = days.map((d) =>
      findPlaces(
        db,
        {
          ...request,
          where: { ...where, day: d.number },
          open:
            request.open?.day === 'every' ? { day: d.number } : request.open,
        },
        context,
        { all: true },
      ),
    );
    const results = distinct(
      rank(
        answers
          .flatMap((a) => a.all)
          .map((p) => ({ ...p, score: -p.position.along })),
      ),
    );
    return {
      type: 'places',
      results: routeResults(results, planRange(context), context.limit || 20),
      hasMore: results.length > (context.limit || 20),
      area: isSection(where) ? `${{start:'First',middle:'Middle',end:'Last'}[where.part]} section of each day`
        : `Near every day ${where.part}`,
      ...(answers[0].widths && { widths: answers[0].widths }),
      note: [...new Set(answers.map((a) => a.note).filter(Boolean))].join(' '),
      truncated: answers.some((a) => a.truncated),
      ...(all ? { all: results } : {}),
    };
  }
  return scopedPlaces(db, request, context, scope(db, request, context), all);
}

function scopedPlaces(db, request, context, sc, all) {
  const { kinds, cuisine } = placeKinds(request.what, request.cuisine);
  // Only the candidate boxes share the widest radius. Unmapped kinds use 1 km.
  const width = kind => {
    const km = routeKm.get(kind) ?? 1;
    return request.radius?.value ?? (context.plan?.hiking ? hikingKm.get(km) ?? km : km);
  };
  const widths = [...new Set(kinds.map(width))];
  const corridor = () => boxes(sc.line, Math.max(...widths));
  if (request.open?.day)
    context = { ...context, openDate: dayDate(request.open.day, context) };
  const implicit = Object.keys(sc.w).length === 1 && sc.w.scope === 'view';
  const alongRoute = sc.line || (
    implicit &&
    context.plan?.coordinates?.length > 1 &&
    crossesView(context.plan.coordinates, context.view)
  );
  // A route position costs a search of the line, so only route scopes measure it.
  const ds = planKm(context);
  const position = (range) => routePositions(context.plan.coordinates, ds, range);
  const ahead = sc.w.along?.ref === 'here' && !sc.w.along.at && !sc.w.part;
  const onRoute = (sc.range || sc.endpoint || alongRoute || all) && context.plan?.coordinates?.length > 1;
  const found = new Map();
  let truncated = false,
    unknown = 0;
  function collect(bounds) {
    for (const box of bounds) {
      const rows = categoryRows(db, kinds, box, sc.focus);
      if (rows.length > 2000) truncated = true;
      for (const p of rows.slice(0, 2000)) found.set(p.source, p);
      if (found.size >= 20000) {
        truncated = true;
        break;
      }
    }
  }
  const filter = () => {
    unknown = 0;
    const project = onRoute ? position(sc.range) : null;
    return [...found.values()].flatMap((p) => {
      const point = [p.lon, p.lat], km = distance(point, sc.focus);
      if (sc.radial !== null && km > sc.radial) return [];
      let visits, pos;
      if (sc.line) {
        visits = project(point, width(p.kind));
        // As in the planner list, a shared endpoint belongs to the day ending there.
        if (visits[0]?.along === sc.dayStart || (ahead && visits[0]?.along === sc.range[0])) visits.shift();
        if (!visits.length) return [];
        pos = ahead ? visits[0] : visits.reduce((a,b) => a.distance <= b.distance ? a : b);
      } else if (sc.endpoint) {
        // A loop's start and finish share a coordinate but belong to different legs.
        const km = sc.anchor?.along ?? sc.range[sc.w.part === 'start' ? 0 : 1];
        const passes = project(point, sc.radial);
        pos = passes.length ? passes.reduce((a,b) => Math.abs(a.along-km) <= Math.abs(b.along-km) ? a : b) : project(point);
      } else pos = project?.(point) ?? null;
      if (ahead && pos.along <= sc.range[0]) return [];
      if (cuisine && !servesCuisine(p, cuisine)) return [];
      const opening = request.open ? context.openingState(p, request.open, context) : null;
      if (opening === 'unknown') unknown++;
      if (opening && opening !== 'open') return [];
      return [
        {
          ...p,
          distance: km,
          position: pos,
          ...(all && visits ? { visits } : {}),
          score: alongRoute ? -pos.along : -km,
          precision: 'place',
          opening,
          why: {
            category: p.kind,
            order: ahead ? 'Distance ahead on the route' : alongRoute
              ? 'Spread along route, favouring nearby places'
              : 'Distance from search centre',
          },
        },
      ];
    });
  };
  collect(sc.line && sc.radial === null ? corridor() : sc.bounds);
  let results = filter();
  const notes = [];
  if (!results.length && implicit && request.radius === undefined) {
    for (const km of WIDEN_KM) {
      if (
        km < distance(centre(context.view), [context.view[2], context.view[3]])
      )
        continue;
      found.clear();
      sc.radial = km;
      collect([around(sc.focus, km)]);
      results = filter();
      if (results.length) {
        sc.area = `Within ${km} km of the map centre`;
        notes.push(`No match in this map view. Search widened to ${km} km.`);
        break;
      }
    }
  }
  // A pointed section may widen. A requested day, interval or anchor is a hard limit.
  if (!results.length && sc.range && !request.where && !ahead && !sc.w.near && !sc.w.before && !sc.w.after && !all) {
    const route = lineOf(context),
      total = ds.at(-1),
      // A route point has no line: its area is a circle around it.
      point = sc.line ? null : position(sc.range)(sc.focus).along,
      [from, to] = sc.line ? sc.range : [point, point];
    for (const km of WIDEN_KM) {
      const range = [Math.max(0, from - km), Math.min(total, to + km)];
      found.clear();
      Object.assign(sc, { range, line: slice(route, ...range, ds), radial: null });
      collect(corridor());
      results = filter();
      const before = range[0] === 0 || results.some((p) => p.position.along < from),
        after = range[1] === total || results.some((p) => p.position.along > to);
      if (before && after) break;
    }
    if (results.length) {
      const span = sc.range.map((km) => km.toFixed(1)).join('–');
      sc.area = `Route km ${span}`;
      notes.push(`No match in this part of the route. Search widened to km ${span}.`);
    }
  }
  if (unknown)
    notes.push(
      `${unknown} mapped places have unknown opening hours and are excluded.`,
    );
  if (request.open)
    notes.push(
      'Opening hours come from map tags. They do not predict arrival time.',
    );
  if (truncated)
    notes.push(
      'This area has more matches than can be checked at once. Zoom in or narrow the request.',
    );
  const sorted = distinct(rank(results)),
    limit = context.limit || 20;
  return {
    type: 'places',
    results: alongRoute && !ahead ? routeResults(sorted, sc.range || planRange(context), limit) : sorted.slice(0, limit),
    hasMore: sorted.length > limit,
    area: sc.area,
    ...(sc.anchor && {anchor:sc.anchor}),
    note: notes.join(' '),
    truncated,
    ...(sc.line && sc.radial === null ? { range: sc.range, widths } : sc.endpoint && { endpoint: sc.endpoint }),
    ...(all && { all: sorted }),
  };
}

export function resolve(db, request, context) {
  if (request.type === 'none' || request.type === 'place') {
    const near = request.near ? resolvePoint(db, request.near, context, centre(context.view), true) : null;
    const view = near ? around(near.coordinate, 5) : context.view;
    return {
      type: 'places',
      ...search(db, {
        q: context.q,
        name: request.name || context.q,
        view,
        withinKm: request.near ? 5 : undefined,
        limit: context.limit,
      }),
      ...(near ? { anchor:near, area: `Within 5 km of ${near.label}` } : {}),
    };
  }
  if (request.type === 'places') return findPlaces(db, request, context);
  const line = context.plan?.coordinates || [],
    ds = planKm(context),
    total = ds.at(-1);
  const changes = [];
  let description = '';
  // The longest stretches first. Only the shown ones get coordinates: each slice reads the line.
  const longest = (stretches, name) =>
    stretches
      .sort((a, b) => b.to - b.from - (a.to - a.from))
      .slice(0, 20)
      .map((s) => ({ ...s, label: name, coordinates: slice(line, s.from, s.to, ds) }));
  if (request.type === 'route') {
    const from = resolvePoint(
      db,
      request.from || (context.here ? { here: true } : { plan: 'start' }),
      context,
    );
    const via = (request.via || []).map((p) =>
      resolvePoint(db, p, context, from.coordinate),
    );
    const to = resolvePoint(
      db,
      request.to,
      context,
      via.at(-1)?.coordinate || from.coordinate,
    );
    changes.push({
      op: 'route',
      points: [from, ...via, to],
      bike: request.bike,
      goal: request.goal,
      days: request.days,
      perDay: request.per_day,
    });
    description = `Route from ${from.label} to ${to.label}${via.length ? ' via ' + via.map((p) => p.label).join(', ') : ''}`;
  } else if (request.type === 'end_day') {
    lineOf(context);
    const days =
      request.day === 'every'
        ? context.plan.days
            .filter((d) => !d.rest && d.to < total)
            .map((d) => d.number)
        : [dayNumber(request.day, context)];
    for (const day of days) {
      const range = dayRange(day, context);
      if (range[1] === total)
        throw new Error(
          'The final day ends at the route finish. Choose an earlier day.',
        );
      const p = resolvePoint(db, request.at, context, at(line, range[1], ds));
      changes.push({ op: 'end_day', day, point: p });
    }
    description = `Move ${changes.length === 1 ? `Day ${changes[0].day} end to ${changes[0].point.label}` : 'the day ends'}`;
  } else if (request.type === 'add_point') {
    const sc = scope(db, request, context);
    if (request.every) {
      const range = sc.range || planRange(context);
      if (request.every.value <= 0)
        throw new Error('Choose a repeat distance greater than zero.');
      const span = request.every.unit === 'h'
        ? hoursAt(range[1], context) - hoursAt(range[0], context)
        : range[1] - range[0];
      if (Math.ceil(span / request.every.value) - 1 > 50)
        throw new Error('This checks more than 50 stop intervals. Use a larger interval.');
      let km = range[0];
      while (km < range[1]) {
        if (
          (request.every.unit === 'km' &&
            km + request.every.value >= range[1]) ||
          (request.every.unit === 'h' &&
            hoursAt(km, context) + request.every.value >=
              hoursAt(range[1], context))
        )
          break;
        const next = alongRange(
          { ref: 'start', at: request.every },
          [km, range[1]],
          context,
        )[0];
        if (next <= km) throw new Error('The repeat interval does not advance along the route.');
        if (next >= range[1]) break;
        km = next;
        const point = resolvePoint(db, request.point, context, at(line, km, ds));
        if (
          !changes.some(
            (c) => distance(c.point.coordinate, point.coordinate) < 0.02,
          )
        )
          changes.push({
            op: 'add_point',
            kind: request.kind || 'stop',
            point,
          });
        if (changes.length > 50)
          throw new Error(
            'This adds more than 50 stops. Use a larger interval.',
          );
      }
    } else {
      let point;
      if (request.point.kind && (sc.range || sc.endpoint)) {
        // The closest place to the start of an interval can be on a different day.
        const lookup = { type: 'places', what: [request.point.kind], where: sc.w };
        const { all } = scopedPlaces(db, lookup, context, sc, true);
        const p = all.reduce((best, row) => !best || row.distance < best.distance ? row : best, null);
        if (!p) throw new Error(`No mapped ${label(request.point.kind)} in this part of the route.`);
        point = pointResult([p.lon, p.lat], p.name, { source: p.source, kind: p.kind, along: p.position.along });
      } else {
        point = resolvePoint(db, request.point, context, sc.focus);
      }
      changes.push({
        op: 'add_point',
        kind: request.kind || 'visit',
        point,
      });
    }
    if (!changes.length) throw new Error('No stop fits inside that interval.');
    description =
      changes.length === 1
        ? `Add ${changes[0].point.label}`
        : `Add ${changes.length} stops`;
  } else if (request.type === 'remove_point') {
    const points = (context.plan?.points || []).filter(
      (p) => !['start', 'finish'].includes(p.kind),
    );
    const matched = request.point.name
      ? points.filter((p) => norm(p.label) === norm(request.point.name))
      : request.point.kind
        ? points.filter((p) => placeKinds([request.point.kind]).kinds.includes(p.placeKind))
        : points.filter(
            (p) =>
              distance(
                p.coordinate,
                resolvePoint(db, request.point, context).coordinate,
              ) < 0.05,
          );
    if (matched.length !== 1)
      throw new Error(
        matched.length
          ? 'More than one point matches. Select it on the map.'
          : 'No plan point matches this request.',
      );
    changes.push({ op: 'remove_point', id: matched[0].id });
    description = `Remove ${matched[0].label}`;
  } else if (request.type === 'split') {
    const sc = scope(db, request, context),
      range = sc.range || planRange(context);
    let count = request.days;
    if (request.per_day) {
      if (request.per_day.value <= 0)
        throw new Error('Choose a daily target greater than zero.');
      const span =
        request.per_day.unit === 'h'
          ? hoursAt(range[1], context) - hoursAt(range[0], context)
          : range[1] - range[0];
      count = Math.ceil(span / request.per_day.value);
    }
    if (count < 1 || count > 14)
      throw new Error('Choose between 1 and 14 riding days.');
    const boundaries =
      request.per_day?.unit === 'h'
        ? Array.from({ length: count - 1 }, (_, i) =>
            kmQuantity(
              {
                unit: 'h',
                value:
                  hoursAt(range[0], context) +
                  ((hoursAt(range[1], context) - hoursAt(range[0], context)) *
                    (i + 1)) /
                    count,
              },
              context,
            ),
          )
        : undefined;
    changes.push({ op: 'split', range, count, boundaries });
    description = `Split ${request.where ? 'this section' : 'the route'} into ${count} days`;
  } else if (request.type === 'join') {
    const a = dayRange(request.day, context),
      b = dayRange(request.day + 1, context);
    changes.push({ op: 'join', day: request.day, range: [a[0], b[1]] });
    description = `Join Days ${request.day} and ${request.day + 1}`;
  } else if (request.type === 'reverse') {
    lineOf(context);
    changes.push({ op: 'reverse' });
    description = 'Reverse the route';
  } else if (request.type === 'stretches') {
    if (request.what.startsWith('gap:')) {
      if (request.min && request.min.unit !== 'km')
        throw new Error('Use kilometres for a mapped-place gap.');
      const where = request.where || context.pointing || { scope: 'route' };
      const found = findPlaces(
        db,
        {
          type: 'places',
          what: [request.what.slice(4)],
          where: where.part && !isSection(where) ? { ...where, section: true } : where,
          radius: request.radius,
        },
        context,
        { all: true },
      );
      if (!found.range || !found.widths)
        throw new Error('Choose a route or a stretch to measure gaps.');
      if (found.truncated)
        throw new Error(
          'Narrow this section to check all mapped places before measuring gaps.',
        );
      const { range, widths } = found;
      const distances = widths.sort((a,b) => a-b).map(km => km < 1 ? `${km * 1000} m` : `${km} km`);
      const positions = [
        range[0],
        ...found.all
          .flatMap((p) => (p.visits ?? [p.position]).map(pos => pos.along))
          .filter((k) => k >= range[0] && k <= range[1])
          .sort((a, b) => a - b),
        range[1],
      ];
      const gaps = positions
        .slice(1)
        .map((to, i) => ({ from: positions[i], to }))
        .filter((s) => s.to > s.from && s.to - s.from >= (request.min?.value || 0));
      return {
        type: 'stretches',
        stretches: longest(gaps, `No mapped ${label(request.what.slice(4))}`),
        area: found.area,
        note: `Gaps use mapped places within ${distances.join(' or ')} of the route${widths.length > 1 ? ' by category' : ''}. Missing map data can make a gap look longer.`,
      };
    }
    const sc = scope(db, request, context),
      range = sc.range || planRange(context);
    const segments = context.plan.segments;
    if (!segments)
      throw new Error(
        'This route has no verified surface, gradient or access data yet.',
      );
    const found = segments
      .filter(
        (s) =>
          s.kind === request.what && s.to >= range[0] && s.from <= range[1],
      )
      .map((s) => ({
        ...s,
        from: Math.max(s.from, range[0]),
        to: Math.min(s.to, range[1]),
      }))
      .filter(
        (s) =>
          !request.min ||
          (request.min.unit === 'km'
            ? s.to - s.from
            : request.min.unit === 'm'
              ? s.ascent
              : s.gradient) >= request.min.value,
      );
    return { type: 'stretches', stretches: longest(found, label(request.what)), area: sc.area };
  } else throw new Error('This request type is not supported.');
  return {
    type: 'change',
    changes,
    description,
    area: 'Current plan',
    results: [],
    note: 'Review the change, then Apply. Undo restores the previous plan.',
  };
}
