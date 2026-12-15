/** Saves routes and rides in the library of the page's origin, through the hook of the cover page. `planner` is the address of the planner page. */
export async function fill(page, planner, { routes = [], rides = [] }) {
  await page.goto(`${planner}?cover=none`);
  await page.waitForFunction(() => window.coverTest);
  await page.evaluate(async ({ routes, rides }) => {
    const { library } = window.coverTest;
    for (const route of routes) await library.saveRoute(route);
    for (const { record, file } of rides) await library.addRide(record, new Blob([file]));
  }, { routes, rides });
}

/** `count` stored plans of one drawn leg each, on a grid inside the box, the first the newest. A drawn leg needs no router. */
export function denseRoutes(count, [west, south, east, north]) {
  const side = Math.ceil(Math.sqrt(count));
  return Array.from({ length: count }, (_, i) => {
    const lon = west + (east - west) * (i % side + 0.25) / side, lat = south + (north - south) * (Math.floor(i / side) + 0.25) / side;
    const to = [lon + (east - west) / side / 2, lat + (north - south) / side / 2];
    const bike = ['gravel', 'road', 'touring', 'mtb', 'hiking'][i % 5], lengthM = 8000 + 500 * i;
    return {
      id: `dense-${i}`, name: `Route ${String(i + 1).padStart(3, '0')}`, updatedAt: Date.UTC(2026, 9, 1) - i * 86_400_000,
      trip: { mode: 'route', bike, days: 1, routeOrder: [], points: [
        { id: 'Start', kind: 'start', label: 'Start', coordinate: [lon, lat] },
        { id: 'Finish', kind: 'finish', label: 'Finish', coordinate: to, leg: 'drawn', drawn: [[lon, lat, 500], [...to, 900]] },
      ] },
      summary: { line: [lon, lat, ...to], heights: [500, 900], bounds: [lon, lat, ...to], lengthM, climbM: 400, highestM: 900, seconds: lengthM / 5, bike, days: 1 },
    };
  });
}

/** A ride from a GPX file of `count` points 10 s apart, about 30 m each, north-east from `[lon, lat]`. */
export function gpxRide([lon, lat], count, start = Date.UTC(2026, 9, 24, 7) / 1000) {
  const point = i => [lon + 0.0003 * i, lat + 0.0002 * i, 600 + 300 * Math.sin(i / 200)];
  const iso = seconds => new Date(seconds * 1000).toISOString();
  const file = `<?xml version="1.0"?><gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>${
    Array.from({ length: count }, (_, i) => point(i)).map(([x, y, z], i) => `<trkpt lat="${y.toFixed(5)}" lon="${x.toFixed(5)}"><ele>${z.toFixed(1)}</ele><time>${iso(start + 10 * i)}</time></trkpt>`).join('')
  }</trkseg></trk></gpx>`;
  const [ends, seconds] = [[point(0), point(count - 1)], 10 * (count - 1)];
  return {
    file,
    record: {
      key: iso(start).replace(/[-:]|\.000/g, ''), name: 'Recorded ride', source: 'file', format: 'gpx', maxHr: null, ftp: null,
      summary: { line: ends.flatMap(([x, y]) => [x, y]), heights: ends.map(([, , z]) => z), bounds: [...ends[0].slice(0, 2), ...ends[1].slice(0, 2)],
        lengthM: 30 * (count - 1), climbM: 300, highestM: 900, seconds, movingS: seconds, start, bike: 'gravel' },
    },
  };
}
